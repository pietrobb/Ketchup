//! A DXF drawing written back with what was changed of it in Kečup as an underlay
//! ([`crate::underlay::edits`]). The source file's own text is kept byte for byte: its
//! header, tables, styles, blocks and every entity not changed. The entities taken out are
//! left out, the moved ones are mapped where they lie (a hatch by its boundary, pattern and
//! seeds; a dimension with a block of its own drawn as it lies), and after the drawing's own come
//! the copies, with handles of their own, and the shapes drawn, as LINE, LWPOLYLINE, ARC,
//! CIRCLE and TEXT on their layers. The source must be the drawing the underlay was read
//! from: it is read again, and its lines must be the underlay's.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::ops::Range;

mod compare;
mod dimension;
mod draw_order;
mod drawn;
mod groups;
mod leader;
mod line_limit;
mod linetypes;
mod refusal;
mod rehatch;
mod retext;
mod revisions;
mod weights;

pub use compare::Difference;
use dimension::{DimensionHead, Measured};
use line_limit::{escaped_beyond_ascii, within_line_limit};
pub use refusal::{DxfEditRefusal, EditOfObject, EditedDxfError, TextWritten};
pub use revisions::{
    OverlayLayers, RevisedEntity, Revision, RevisionComparison, compare_revisions, revision_overlay,
};

use super::DxfImportOptions;
use super::code_page::CodePage;
use super::text::unicode_escapes;
use super::underlay::read_dxf_underlay_or_empty;
use super::underlay::text_encoding;
use crate::import::{ImportLengthUnit, ImportUnitAuthority};
use crate::tolerance::NEGLIGIBLE;
use crate::underlay::UnderlayLines;
use crate::underlay::drawn::{AddedObject, DrawnShape, readable_rotation};
use crate::underlay::edits::UnderlayEdits;
use crate::underlay::objects::{Affine, ObjectKind, UnderlayObject, apply};
use crate::underlay::read_dimension::ReadDimension;

/// The units a drawing that declares none may have been read in.
const UNITS: [ImportLengthUnit; 9] = [
    ImportLengthUnit::Millimetre,
    ImportLengthUnit::Centimetre,
    ImportLengthUnit::Decimetre,
    ImportLengthUnit::Metre,
    ImportLengthUnit::Kilometre,
    ImportLengthUnit::Inch,
    ImportLengthUnit::Foot,
    ImportLengthUnit::Yard,
    ImportLengthUnit::Mile,
];

/// A drawing written with its changes.
#[derive(Debug)]
pub struct EditedDxf {
    pub dxf: Vec<u8>,
    /// The entities, none of them edited, that read as other lines than the underlay's:
    /// changed in the file since it was imported, or read differently by this Kečup. They
    /// are written as the file has them, and said (review 2026-11-04 CD-140).
    pub changed_in_file: usize,
    /// The entities the file has that the underlay has no object of: added to the file
    /// since it was imported. They are written as the file has them, and said. A count of
    /// 0 for each does not prove the file unchanged: an entity no line was read from is
    /// not compared.
    pub added_in_file: usize,
    /// The objects of the underlay, none of them edited, whose entity the file no longer
    /// has: deleted there since it was imported. They are left out, as the file has it,
    /// and said (review 2026-11-04 r19 P3: they refused the whole drawing).
    pub removed_in_file: usize,
}

/// What [`rebinds`] found of a file that reads as other lines than the underlay's.
#[derive(Clone, Copy, Default)]
struct Rebound {
    changed: usize,
    added: usize,
    removed: usize,
}

/// `source`, the drawing `lines` were read from with `options`, written with `edits`. A
/// drawing that declares no unit may have been read in another unit than `options` gives:
/// the one its lines match is taken.
pub fn write_edited_dxf(
    source: &[u8],
    options: DxfImportOptions,
    lines: &UnderlayLines,
    edits: &UnderlayEdits,
) -> Result<EditedDxf, EditedDxfError> {
    // The read is let go before the drawing is parsed, so the two are not held at once
    // (review 2026-10-29 CD-63).
    let frame = frame_of(source, options, lines, edits)?;
    let encoding =
        text_encoding(&mut Cursor::new(source), options).map_err(EditedDxfError::Read)?;
    let mut drawing = Drawing::parse(source, encoding.code_page)?;
    // The header names the code page the texts are read and written in, so the drawing
    // reads so again, however few of its texts are left (review 2026-11-04 r19 UL-161).
    drawing.code_page_renamed = encoding.code_page_over_header().map(str::to_owned);
    drawing.escapes = encoding.escapes_beyond_ascii();
    let escapes = drawing.escapes.then_some(encoding.code_page);
    let (frame, rebound) = match frame {
        Ok(frame) => frame,
        Err(Some(refusal)) => return Err(refusal.into()),
        // The file is blamed only when its entities are not those the lines were read
        // from (review 2026-10-29 CD-64).
        Err(None) => {
            return Err(if drawing.has_entities_of(&lines.objects().objects) {
                DxfEditRefusal::ReadDifferently
            } else {
                DxfEditRefusal::NotTheSource
            }
            .into());
        }
    };
    let mut dxf = drawing.write(lines, edits, &frame)?;
    // A text drawn into a drawing read in its code page escapes what the page has not as
    // well, so every drawing written is held to the line limit, counted as it is read
    // (review 2026-11-07 UL-220, capability review).
    let mut read_in = drawing.code_page.filter(|_| !drawing.utf8);
    let written = match (escapes, read_in) {
        (Some(_), _) => TextWritten::Escaped,
        (None, Some(_)) => TextWritten::CodePage,
        (None, None) => TextWritten::AsRead,
    };
    if let Some(code_page) = escapes {
        dxf = escaped_beyond_ascii(&dxf, code_page);
        read_in = None;
    }
    let dxf = within_line_limit(dxf, read_in, written, drawing.next_handle)?;
    Ok(EditedDxf {
        dxf,
        changed_in_file: rebound.changed,
        added_in_file: rebound.added,
        removed_in_file: rebound.removed,
    })
}

/// How `lines` lie against the units of `source`, when reading it gives them (or, for
/// `edits`, binds them again: [`rebinds`]): as `options` read it, or for a drawing that
/// declares no unit, in the unit its lines are scaled by against that read; with the
/// entities bound again that read as other lines, and those added. At most two reads, not
/// one in each unit (review 2026-10-29 CD-63).
fn frame_of(
    source: &[u8],
    options: DxfImportOptions,
    lines: &UnderlayLines,
    edits: &UnderlayEdits,
) -> Result<Bound, EditedDxfError> {
    let read = read_dxf_underlay_or_empty(source, options).map_err(EditedDxfError::Read)?;
    // Bound as read, or again (review 2026-11-04 P3: also in the unit a drawing that
    // declares none was read in).
    let bound = |read: &super::underlay::DxfUnderlay| {
        // A drawing made in Kečup with no file of its own has no object of the file: its
        // layers are not the empty file's, which has none either.
        let none_read = |lines: &UnderlayLines| lines.objects().objects.is_empty();
        let changed = if read.lines == *lines || (none_read(lines) && none_read(&read.lines)) {
            Ok(Rebound::default())
        } else {
            rebinds(&read.lines, lines, edits, read.offset_mm)
        };
        changed.map(|changed| {
            let frame = Frame {
                mm_per_unit: read.units.millimetres_per_unit(),
                offset_mm: read.offset_mm,
                pattern_units: lines.pattern_unit_mm() / read.lines.pattern_unit_mm(),
            };
            (frame, changed)
        })
    };
    let first = bound(&read);
    if first.is_ok() || read.units.authority() != ImportUnitAuthority::UserDeclared {
        return Ok(first);
    }
    let Some(unit) = unit_scaled_to(&read, lines) else {
        return Ok(first);
    };
    drop(read);
    let other = read_dxf_underlay_or_empty(
        source,
        DxfImportOptions::new(Some(unit)).with_geo_origin(options.geo_origin_mm()),
    )
    .map_err(EditedDxfError::Read)?;
    Ok(match bound(&other) {
        Err(None) => first,
        other => other,
    })
}

/// The id of the first object each edit of `edits.added` adds after the drawing's own
/// `objects`, as read: a copy of an object takes as many ids as it is with all it placed.
fn added_ids(objects: &[UnderlayObject], edits: &UnderlayEdits) -> Vec<u32> {
    let mut tree = vec![1_u32; objects.len()];
    for (index, object) in objects.iter().enumerate().rev() {
        if let Some(parent) = object
            .parent
            .and_then(|parent| usize::try_from(parent).ok())
            && parent < index
        {
            tree[parent] = tree[parent].saturating_add(tree[index]);
        }
    }
    let mut id = u32::try_from(objects.len()).unwrap_or(u32::MAX);
    edits
        .added
        .iter()
        .map(|edit| {
            let first = id;
            id = id.saturating_add(
                edit.copy_of()
                    .and_then(|of| usize::try_from(of).ok())
                    .and_then(|of| tree.get(of).copied())
                    .unwrap_or(1),
            );
            first
        })
        .collect()
}

/// How the lines lie against the drawing, with what was bound again; or why not: the
/// edited object changed in the file, or `None` where the drawing does not read alike.
type Bound = Result<(Frame, Rebound), Option<DxfEditRefusal>>;

/// Whether `edits` of `lines`, read from a drawing by an earlier Kečup, are bound again to
/// that drawing as this Kečup reads it, `read`, though some entities read as other lines
/// now (review 2026-11-02 CD-120): each top-level object of `lines` is an object of `read`
/// of its handle and kind (the n-th of them, in a drawing without handles), so the edits
/// name the same entities; each object moved, stretched, copied or taken out lies where it
/// lay, so an edit does to it what was seen; and at least one object does, so both lie
/// alike against the drawing's units. The entities are written from the file, not from
/// either read, so one read differently and not edited is written as the file has it, as
/// is one the file gained since (review 2026-11-04 CD-140): how many of each, when bound
/// again. An edited object that does not lie where it lay, while another does, is named
/// (review 2026-11-04 r19 CD-163). Their points are compared, and placed, where the file
/// has them, `offset_mm` from where the lines do (review 2026-11-06 r23 CD-202).
fn rebinds(
    read: &UnderlayLines,
    lines: &UnderlayLines,
    edits: &UnderlayEdits,
    offset_mm: [f64; 2],
) -> Result<Rebound, Option<DxfEditRefusal>> {
    type Key = (u64, &'static str, usize);
    /// The top-level objects by key, each with its id.
    fn tops(lines: &UnderlayLines) -> BTreeMap<Key, usize> {
        let mut seen = BTreeMap::<(u64, &'static str), usize>::new();
        let mut tops = BTreeMap::new();
        for (id, object) in lines.objects().objects.iter().enumerate() {
            if object.parent.is_some() {
                continue;
            }
            let kind = object.kind.name();
            let nth = seen.entry((object.handle, kind)).or_default();
            tops.insert((object.handle, kind, *nth), id);
            *nth += 1;
        }
        tops
    }
    /// The top-level object that placed object `id`, or `id` itself.
    fn top_of(lines: &UnderlayLines, mut id: usize) -> usize {
        let objects = &lines.objects().objects;
        while let Some(parent) = objects
            .get(id)
            .and_then(|object| object.parent)
            .and_then(|parent| usize::try_from(parent).ok())
            .filter(|&parent| parent < id)
        {
            id = parent;
        }
        id
    }
    let (now, then) = (tops(read), tops(lines));
    if then.is_empty() {
        return Err(None);
    }
    // An object taken out names an entity as a moved one does, so it too must lie where
    // it lay, with what it placed; and an object an insert placed is checked with the
    // insert (review 2026-11-04 CD-140: the entity of its handle, or its place, could be
    // another one in a file changed since). An object taken out is so whatever was done
    // to it before (review 2026-11-06 r23 CD-200: one moved, then taken out, was taken
    // for moved, and refused where the file had deleted it too), unless a copy of it is
    // left, which needs its entity; a copy taken out does not (review 2026-11-08 CD-240:
    // a discarded edit takes its copies out so).
    let mut edited = BTreeMap::new();
    for (ids, edit) in [
        (
            edits
                .added
                .iter()
                .zip(added_ids(&lines.objects().objects, edits))
                .filter(|(_, first)| !edits.removed_objects.contains(first))
                .filter_map(|(added, _)| added.copy_of())
                .collect::<Vec<_>>(),
            EditOfObject::Copied,
        ),
        (
            edits.removed_objects.iter().copied().collect(),
            EditOfObject::Removed,
        ),
        (
            edits.moved_objects.keys().copied().collect(),
            EditOfObject::Moved,
        ),
        // A polyline whose corners were moved is reshaped as a stretched line is, and so is
        // a dimension drawn anew.
        (
            (edits.stretched_objects.keys())
                .chain(edits.reshaped_objects.keys())
                .chain(edits.redimensioned_objects.keys())
                .copied()
                .collect(),
            EditOfObject::Stretched,
        ),
        // Its 370 is written into the entity the file has now.
        (
            edits.weighted_objects.keys().copied().collect(),
            EditOfObject::Weighed,
        ),
        // So are its 6 and 48.
        (
            edits.linetyped_objects.keys().copied().collect(),
            EditOfObject::Linetyped,
        ),
        // So are its 62 and 420.
        (
            edits.colored_objects.keys().copied().collect(),
            EditOfObject::Colored,
        ),
        // And its 8.
        (
            edits.layered_objects.keys().copied().collect(),
            EditOfObject::Layered,
        ),
        // And its letters, height, angle and style.
        (
            edits.retexted_objects.keys().copied().collect(),
            EditOfObject::Retexted,
        ),
        // And its boundary and pattern.
        (
            edits.rehatched_objects.keys().copied().collect(),
            EditOfObject::Rehatched,
        ),
    ] {
        for id in ids {
            if let Ok(at) = usize::try_from(id) {
                edited.entry(top_of(lines, at)).or_insert((id, edit));
            }
        }
    }
    // Without handles an entity is told by its place among the others alone: where the
    // file has gained, lost or reordered some, the one in an object's place is another's,
    // so no place is named (review 2026-11-06 P3).
    let unhandled = |lines: &UnderlayLines| -> Vec<&'static str> {
        let objects = &lines.objects().objects;
        objects
            .iter()
            .filter(|object| object.parent.is_none() && object.handle == 0)
            .map(|object| object.kind.name())
            .collect()
    };
    if unhandled(lines) != unhandled(read) {
        let objects = &lines.objects().objects;
        let refusals = edited
            .iter()
            .filter(|(top, _)| objects[**top].handle == 0)
            .map(|(_, &(object, _))| DxfEditRefusal::NoHandle { object })
            .collect();
        if let Some(refusal) = DxfEditRefusal::all(refusals) {
            return Err(Some(refusal));
        }
    }
    let (mut lies_alike, mut changed, mut removed, mut refused) = (false, 0, 0, Vec::new());
    for (key, &id) in &then {
        let Some(&found) = now.get(key) else {
            // Taken out in Kečup and in the file alike: both agree (review 2026-11-06
            // CD-180).
            if let Some(&(object, edit)) = edited.get(&id)
                && edit != EditOfObject::Removed
            {
                refused.push(DxfEditRefusal::DeletedInFile {
                    object,
                    handle: key.0,
                    kind: key.1.to_owned(),
                    edit,
                    was_mm: compare::place_mm(lines, id, offset_mm),
                });
            }
            removed += 1;
            continue;
        };
        let difference = compare::difference(lines, id, read, found, offset_mm);
        if let (Some(difference), Some(&(object, edit))) = (difference, edited.get(&id)) {
            refused.push(DxfEditRefusal::ChangedInFile {
                object,
                handle: key.0,
                kind: key.1.to_owned(),
                edit,
                difference,
                was_mm: compare::place_mm(lines, id, offset_mm),
                now_mm: compare::place_mm(read, found, offset_mm),
            });
        }
        let alike = difference.is_none();
        lies_alike |= alike && compare::draws(lines, id);
        changed += usize::from(!alike);
    }
    // Where nothing lies where it lay, the drawing reads otherwise as a whole, and no
    // object is blamed.
    if !lies_alike {
        return Err(None);
    }
    // Every edit refused is named at once, so N of them are not N rounds (review
    // 2026-11-06 P3).
    if let Some(refused) = DxfEditRefusal::all(refused) {
        return Err(Some(refused));
    }
    let added = now.keys().filter(|key| !then.contains_key(*key)).count();
    Ok(Rebound {
        changed,
        added,
        removed,
    })
}

/// The unit of [`UNITS`], other than the one `read` was read in, whose scale against it
/// is nearest to that of `lines`, as the size of their bounds gives it: unlike where they
/// lie, their size does not hang on what they were moved by.
fn unit_scaled_to(
    read: &super::underlay::DxfUnderlay,
    lines: &UnderlayLines,
) -> Option<ImportLengthUnit> {
    let size = |lines: &UnderlayLines| {
        lines
            .bounds_mm()
            .map(|[low, high]| (high[0] - low[0]).max(high[1] - low[1]))
    };
    let (found, wanted) = (size(&read.lines)?, size(lines)?);
    let read_mm = read.units.millimetres_per_unit();
    let mm_per_unit = wanted / found * read_mm;
    if !(mm_per_unit.is_finite() && mm_per_unit > 0.0) {
        return None;
    }
    UNITS
        .into_iter()
        .filter(|unit| unit.millimetres_per_unit() != read_mm)
        .min_by(|a, b| {
            let off =
                |unit: &ImportLengthUnit| (unit.millimetres_per_unit() / mm_per_unit).ln().abs();
            off(a).total_cmp(&off(b))
        })
}

/// How the underlay's millimetres lie against the drawing's own units.
struct Frame {
    mm_per_unit: f64,
    offset_mm: [f64; 2],
    /// How many of the drawing's linetype scale a linetype scale of the underlay's lines
    /// is: the millimetres a pattern unit draws in the lines over those it draws in the
    /// drawing (its `$LTSCALE` and unit), 1 unless the lines were read before Kečup kept it
    /// or the drawing's `$LTSCALE` changed since.
    pattern_units: f64,
}

impl Frame {
    /// The point of the underlay's lines `point` in the drawing's units.
    fn point(&self, point: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|axis| (point[axis] + self.offset_mm[axis]) / self.mm_per_unit)
    }

    /// The points `points` of the underlay's lines in the drawing's units.
    fn points(&self, points: &[[f64; 2]]) -> Vec<[f64; 2]> {
        points.iter().map(|point| self.point(*point)).collect()
    }

    /// `map`, of the underlay's lines, as the map of the drawing's units.
    fn map(&self, map: &Affine) -> Affine {
        let [[a, b, x], [c, d, y]] = *map;
        let [ox, oy] = self.offset_mm;
        let k = self.mm_per_unit;
        [
            [a, b, (x + ox - (a * ox + b * oy)) / k],
            [c, d, (y + oy - (c * ox + d * oy)) / k],
        ]
    }
}

/// One group of the source: its code, and where its two lines lie. The places are kept in
/// 32 bits, as a drawing holds millions of pairs (review 2026-10-29 CD-63).
struct Pair {
    code: i32,
    /// The start of its code line.
    start: u32,
    /// Its value line, without the line end.
    value: [u32; 2],
    /// Past its value line's end.
    end: u32,
}

impl Pair {
    fn start(&self) -> usize {
        place(self.start)
    }

    fn value(&self) -> Range<usize> {
        place(self.value[0])..place(self.value[1])
    }

    fn end(&self) -> usize {
        place(self.end)
    }
}

/// Where each moved entity went, by handle; `None` for a stretch, which reshapes it.
type Moves = BTreeMap<u64, Option<Affine>>;

/// Whether the entities of handles `a` and `b` were moved apart: one moved and the other
/// not, by different maps, or either stretched (review 2026-10-31 CD-80).
fn apart(moves: &Moves, a: u64, b: u64) -> bool {
    match (moves.get(&a), moves.get(&b)) {
        (None, None) => false,
        (Some(Some(a)), Some(Some(b))) => a != b,
        _ => true,
    }
}

/// A place kept in 32 bits, as the `usize` it was made from.
fn place(at: u32) -> usize {
    usize::try_from(at).unwrap_or(usize::MAX)
}

/// An entity of the ENTITIES section with the vertices or attributes that follow it: the
/// range of its pairs, and where each of its records starts with that record's name.
struct Entity {
    pairs: Range<usize>,
    records: Vec<(usize, String)>,
    handle: Option<u64>,
}

/// The parts of the source that are written anew.
struct Drawing<'a> {
    source: &'a [u8],
    eol: &'static [u8],
    pairs: Vec<Pair>,
    entities: Vec<Entity>,
    /// The entity of each handle, `None` where more than one has it; made once, so that
    /// finding the entities of many objects is not quadratic (review 2026-11-04 r19
    /// CD-162).
    by_handle: BTreeMap<u64, Option<usize>>,
    /// The first pair of the ENTITIES section past its name.
    entities_start: usize,
    /// The pair `ENDSEC` closing the ENTITIES section.
    entities_end: usize,
    /// The value pair of `$HANDSEED`.
    handseed: Option<usize>,
    /// The handle after every handle of the drawing.
    next_handle: Option<u64>,
    /// Whether it is DXF 13 or later: entities carry subclass markers and their owner.
    subclassed: bool,
    /// Whether it knows LWPOLYLINE: DXF 14 or later.
    lightweight: bool,
    /// Whether its entities may have a lineweight (group 370): DXF 2000 or later.
    lineweights: bool,
    /// Whether its entities may have a true color (group 420): DXF 2004 or later.
    true_colors: bool,
    /// Whether its texts are UTF-8: DXF 2007 or later.
    utf8: bool,
    /// Whether its entities may be transparent (group 440): DXF 2010 or later.
    transparency: bool,
    /// Whether what it is written with beyond ASCII is then escaped `\U+XXXX`
    /// ([`line_limit::escaped_beyond_ascii`]).
    escapes: bool,
    /// The code page its texts are read in, if any.
    code_page: Option<CodePage>,
    /// The pair of the value of `$DWGCODEPAGE`.
    code_page_value: Option<usize>,
    /// The name `$DWGCODEPAGE` is written with, where the texts are read in another code
    /// page than it names.
    code_page_renamed: Option<String>,
    /// The owner (group 330) of the entities of model space.
    owner: Option<Vec<u8>>,
    /// The owner pairs written as `owner` instead ([`Self::misowned_entities`]).
    misowned: BTreeSet<usize>,
    /// Each layer name as read, with the bytes the drawing writes it in.
    layers: Vec<(String, Vec<u8>)>,
    /// The blocks of the BLOCKS section.
    blocks: Vec<BlockAt>,
    /// The pair `ENDSEC` closing the BLOCKS section.
    blocks_end: Option<usize>,
    /// The pair `ENDTAB` closing the BLOCK_RECORD table, with the table's handle.
    block_records: Option<(usize, Option<Vec<u8>>)>,
    /// The number after the highest of the drawing's `*D<n>` blocks.
    next_dimension_block: u64,
    /// The pair `BLOCK_RECORD` of model space's block record.
    model_space: Option<usize>,
    /// Where each record of the OBJECTS section starts, and the pair `ENDSEC` closing it.
    objects: Vec<usize>,
    objects_end: Option<usize>,
    /// The pattern of each linetype of the LTYPE table, by upper-case name.
    linetypes: BTreeMap<String, Vec<f64>>,
    /// The pair `ENDTAB` closing the LTYPE table, with the table's handle.
    linetype_table: Option<(usize, Option<Vec<u8>>)>,
    /// The names of the text styles of the STYLE table, upper case, and the pair `ENDTAB`
    /// closing it, with the table's handle.
    text_styles: BTreeSet<String>,
    /// The names of those with an oblique angle (50), upper case.
    slanted_text_styles: BTreeSet<String>,
    text_style_table: Option<(usize, Option<Vec<u8>>)>,
    /// The pair `ENDSEC` closing the TABLES section.
    tables_end: Option<usize>,
    /// The pair `SECTION` of the BLOCKS or ENTITIES section, whichever comes first.
    body_start: Option<usize>,
}

/// A block of the BLOCKS section: the pair `BLOCK` it starts at, its name upper case, the
/// handle of its block record (group 330), and its pair `ENDBLK`.
struct BlockAt {
    start: usize,
    name: String,
    owner: Option<Vec<u8>>,
    endblk: Option<usize>,
}

/// The objects the import read, and the entities they are by order when the drawing has
/// no handles.
struct ReadObjects<'o> {
    objects: &'o [UnderlayObject],
    /// The names of their layers.
    layers: &'o [String],
    by_order: Option<Vec<Option<usize>>>,
}

impl ReadObjects<'_> {
    /// The name of the layer of read object `object`, `0` for none.
    fn layer_name(&self, object: u32) -> &str {
        let object = usize::try_from(object)
            .ok()
            .and_then(|at| self.objects.get(at));
        (object.and_then(|object| {
            self.layers
                .get(usize::try_from(object.layer).unwrap_or(usize::MAX))
        }))
        .map_or("0", String::as_str)
    }
}

/// How [`Drawing::map_groups`] maps the groups of one record.
struct GroupMap<'a> {
    map: &'a Affine,
    rules: &'a Rules,
    mtext: &'a Rules,
    /// Where a multi-line attribute's MTEXT groups start.
    embedded: Option<usize>,
    scale: f64,
    length_scale: f64,
    mirrored: bool,
    turn_deg: f64,
    /// A text's rotation turned to read from left to right in the world.
    readable: &'a dyn Fn(f64) -> f64,
}

/// What mapped dimensions add besides their own entity: their drawn blocks, and the
/// records of those blocks.
struct NewBlocks {
    blocks: Vec<u8>,
    records: Vec<u8>,
    next_dimension: u64,
}

/// The entities the edits add: those drawn under the drawing's own, with their handles, and
/// those over them.
#[derive(Default)]
struct Added {
    under: Vec<u8>,
    fills: Vec<u64>,
    over: Vec<u8>,
    /// The handle of the entity of each object added, by its id.
    handles: BTreeMap<u32, u64>,
}

impl<'a> Drawing<'a> {
    fn parse(source: &'a [u8], encoding: Option<CodePage>) -> Result<Self, EditedDxfError> {
        let pairs = pairs(source)?;
        let eol: &'static [u8] = if source
            .iter()
            .position(|byte| *byte == b'\n')
            .is_some_and(|end| end > 0 && source[end - 1] == b'\r')
        {
            b"\r\n"
        } else {
            b"\n"
        };
        let value = |pair: &Pair| source[pair.value()].trim_ascii();
        let name = |pair: &Pair| String::from_utf8_lossy(value(pair)).to_ascii_uppercase();
        let decode = |bytes: &[u8]| {
            let text = encoding
                .unwrap_or(CodePage::Standard(encoding_rs::UTF_8))
                .decode(bytes)?;
            Some(unicode_escapes(text.trim()).into_owned())
        };
        let mut drawing = Self {
            source,
            eol,
            pairs: Vec::new(),
            entities: Vec::new(),
            by_handle: BTreeMap::new(),
            entities_start: 0,
            entities_end: 0,
            handseed: None,
            next_handle: None,
            subclassed: false,
            lightweight: false,
            lineweights: false,
            true_colors: false,
            utf8: false,
            transparency: false,
            escapes: false,
            code_page: encoding,
            code_page_value: None,
            code_page_renamed: None,
            owner: None,
            misowned: BTreeSet::new(),
            layers: Vec::new(),
            blocks: Vec::new(),
            blocks_end: None,
            block_records: None,
            next_dimension_block: 1,
            model_space: None,
            objects: Vec::new(),
            objects_end: None,
            linetypes: BTreeMap::new(),
            linetype_table: None,
            text_styles: BTreeSet::new(),
            slanted_text_styles: BTreeSet::new(),
            text_style_table: None,
            tables_end: None,
            body_start: None,
        };
        let mut linetype = String::new();
        let mut text_style = String::new();
        let mut section = String::new();
        let mut record = String::new();
        let mut record_at = 0;
        let mut table = (String::new(), None::<Vec<u8>>);
        let mut max_handle = None::<u64>;
        let mut version = Vec::new();
        let mut index = 0;
        while index < pairs.len() {
            let pair = &pairs[index];
            match pair.code {
                0 if name(pair) == "SECTION" => {
                    let next = pairs.get(index + 1).ok_or(DxfEditRefusal::Malformed)?;
                    section = name(next);
                    if matches!(section.as_str(), "BLOCKS" | "ENTITIES") {
                        drawing.body_start.get_or_insert(index);
                    }
                    index += 2;
                    if section == "ENTITIES" {
                        index = drawing.parse_entities(&pairs, index)?;
                    }
                    continue;
                }
                0 => {
                    record = name(pair);
                    record_at = index;
                    match (section.as_str(), record.as_str()) {
                        ("BLOCKS", "BLOCK") => drawing.blocks.push(BlockAt {
                            start: index,
                            name: String::new(),
                            owner: None,
                            endblk: None,
                        }),
                        ("BLOCKS", "ENDBLK") => {
                            if let Some(block) = drawing.blocks.last_mut() {
                                block.endblk = Some(index);
                            }
                        }
                        ("BLOCKS", "ENDSEC") => drawing.blocks_end = Some(index),
                        ("OBJECTS", "ENDSEC") => drawing.objects_end = Some(index),
                        // Not the `EOF` past it: the last record would take in `ENDSEC`.
                        ("OBJECTS", _) if drawing.objects_end.is_none() => {
                            drawing.objects.push(index);
                        }
                        ("TABLES", "ENDTAB") if table.0 == "BLOCK_RECORD" => {
                            drawing.block_records = Some((index, table.1.take()));
                        }
                        ("TABLES", "ENDTAB") if table.0 == "LTYPE" => {
                            drawing.linetype_table = Some((index, table.1.take()));
                        }
                        ("TABLES", "ENDTAB") if table.0 == "STYLE" => {
                            drawing.text_style_table = Some((index, table.1.take()));
                        }
                        ("TABLES", "ENDSEC") => drawing.tables_end = Some(index),
                        _ => {}
                    }
                }
                2 | 5 if section == "TABLES" && record == "TABLE" => {
                    if pair.code == 2 {
                        table = (name(pair), None);
                    } else {
                        table.1 = Some(value(pair).to_vec());
                    }
                }
                2 | 330 if section == "BLOCKS" && record == "BLOCK" => {
                    if let Some(block) = drawing.blocks.last_mut() {
                        if pair.code == 2 && block.name.is_empty() {
                            block.name = name(pair);
                        } else if pair.code == 330 && block.owner.is_none() {
                            block.owner = Some(value(pair).to_vec());
                        }
                    }
                }
                9 if section == "HEADER" => {
                    let next = pairs.get(index + 1).ok_or(DxfEditRefusal::Malformed)?;
                    match name(pair).as_str() {
                        "$HANDSEED" => drawing.handseed = Some(index + 1),
                        "$DWGCODEPAGE" => drawing.code_page_value = Some(index + 1),
                        "$ACADVER" => version = value(next).to_ascii_uppercase(),
                        _ => {}
                    }
                }
                2 if section == "TABLES"
                    && record == "BLOCK_RECORD"
                    && name(pair) == "*MODEL_SPACE" =>
                {
                    drawing.model_space = Some(record_at);
                }
                2 if section == "TABLES" && record == "LTYPE" => {
                    linetype = name(pair);
                    drawing.linetypes.entry(linetype.clone()).or_default();
                }
                49 if section == "TABLES" && record == "LTYPE" => {
                    let length = std::str::from_utf8(value(pair))
                        .ok()
                        .and_then(|text| text.parse::<f64>().ok());
                    if let (Some(length), Some(pattern)) =
                        (length, drawing.linetypes.get_mut(&linetype))
                    {
                        pattern.push(length);
                    }
                }
                2 if section == "TABLES" && record == "STYLE" => {
                    text_style = name(pair);
                    drawing.text_styles.insert(text_style.clone());
                }
                50 if section == "TABLES" && record == "STYLE" => {
                    let angle = std::str::from_utf8(value(pair))
                        .ok()
                        .and_then(|text| text.trim().parse::<f64>().ok());
                    if angle.is_some_and(|angle| angle != 0.0) {
                        drawing.slanted_text_styles.insert(text_style.clone());
                    }
                }
                2 if section == "TABLES" && record == "LAYER" => {
                    if let Some(name) = decode(value(pair)) {
                        drawing.layers.push((name, value(pair).to_vec()));
                    }
                }
                _ => {}
            }
            if matches!(pair.code, 5 | 105)
                && let Some(handle) = hex(value(pair))
            {
                max_handle = max_handle.max(Some(handle));
            }
            index += 1;
        }
        if drawing.entities_end == 0 {
            return Err(DxfEditRefusal::Malformed.into());
        }
        for entity in &drawing.entities {
            // Past the handles of its VERTEX, ATTRIB and SEQEND too, not only its own.
            for pair in &pairs[entity.pairs.clone()] {
                if matches!(pair.code, 5 | 105)
                    && let Some(handle) = hex(value(pair))
                {
                    max_handle = max_handle.max(Some(handle));
                }
                if pair.code == 8
                    && let Some(name) = decode(value(pair))
                    && !drawing.layers.iter().any(|(known, _)| *known == name)
                {
                    drawing.layers.push((name, value(pair).to_vec()));
                }
            }
        }
        let seed = drawing.handseed.and_then(|index| hex(value(&pairs[index])));
        drawing.next_handle = match (seed, max_handle) {
            (None, None) => None,
            (seed, max) => Some(seed.unwrap_or(0).max(max.map_or(1, |max| max + 1))),
        };
        drawing.next_dimension_block = drawing
            .blocks
            .iter()
            .filter_map(|block| block.name.strip_prefix("*D")?.parse::<u64>().ok())
            .max()
            .map_or(1, |last| last.saturating_add(1));
        drawing.subclassed = version.as_slice() >= b"AC1012".as_slice();
        drawing.lightweight = version.as_slice() >= b"AC1014".as_slice();
        drawing.lineweights = version.as_slice() >= b"AC1015".as_slice();
        drawing.true_colors = version.as_slice() >= b"AC1018".as_slice();
        drawing.utf8 = version.as_slice() >= b"AC1021".as_slice();
        drawing.transparency = version.as_slice() >= b"AC1024".as_slice();
        for (index, entity) in drawing.entities.iter().enumerate() {
            if let Some(handle) = entity.handle {
                drawing
                    .by_handle
                    .entry(handle)
                    .and_modify(|found| *found = None)
                    .or_insert(Some(index));
            }
        }
        drawing.pairs = pairs;
        drawing.owner = drawing.space_owner();
        drawing.misowned = drawing.misowned_entities();
        Ok(drawing)
    }

    /// The one entity of handle `handle`.
    fn entity_of_handle(&self, handle: u64) -> Option<usize> {
        self.by_handle.get(&handle).copied().flatten()
    }

    /// Reads the entities from pair `index` on, past the section's start, to its end;
    /// returns the index past its `ENDSEC`.
    fn parse_entities(
        &mut self,
        pairs: &[Pair],
        mut index: usize,
    ) -> Result<usize, EditedDxfError> {
        let value = |pair: &Pair| self.source[pair.value()].trim_ascii();
        let name = |pair: &Pair| String::from_utf8_lossy(value(pair)).to_ascii_uppercase();
        self.entities_start = index;
        let mut current: Option<Entity> = None;
        while index < pairs.len() {
            let pair = &pairs[index];
            if pair.code != 0 {
                if current.is_none() {
                    return Err(DxfEditRefusal::Malformed.into());
                }
                if pair.code == 5
                    && let Some(entity) = current.as_mut()
                    && entity.records.len() == 1
                    && entity.handle.is_none()
                {
                    entity.handle = hex(value(pair));
                }
                index += 1;
                continue;
            }
            let record = name(pair);
            let follows = current.as_ref().is_some_and(|entity| {
                let primary = entity.records[0].1.as_str();
                matches!(record.as_str(), "VERTEX" | "SEQEND")
                    || (record == "ATTRIB" && primary == "INSERT")
            });
            if follows && let Some(entity) = current.as_mut() {
                entity.records.push((index, record));
                index += 1;
                continue;
            }
            if let Some(mut entity) = current.take() {
                entity.pairs.end = index;
                self.entities.push(entity);
            }
            if record == "ENDSEC" {
                self.entities_end = index;
                return Ok(index + 1);
            }
            current = Some(Entity {
                pairs: index..index,
                records: vec![(index, record)],
                handle: None,
            });
            index += 1;
        }
        Err(DxfEditRefusal::Malformed.into())
    }

    /// Whether it has the entity of each top-level object of `objects`: one of its handle
    /// and kind, or for a drawing without handles one in its place
    /// ([`Self::entities_by_order`]).
    fn has_entities_of(&self, objects: &[UnderlayObject]) -> bool {
        let mut tops = objects
            .iter()
            .filter(|object| object.parent.is_none())
            .peekable();
        if tops.peek().is_none() {
            return false;
        }
        if tops.clone().all(|object| object.handle == 0) {
            return self.entities_by_order(objects).is_some();
        }
        tops.filter(|object| object.handle != 0).all(|object| {
            self.entity_of_handle(object.handle)
                .is_some_and(|entity| self.entities[entity].records[0].1 == object.kind.name())
        })
    }

    /// For a drawing without handles (DXF R12, Kečup's own sheets), the entity of each
    /// top-level object of `objects` by their order: the n-th is the n-th entity of model
    /// space of a kind objects are kept of, not hidden. `None` unless both are without handles and each
    /// object has the kind of its entity, one for one (review 2026-10-29 CD-66).
    fn entities_by_order(&self, objects: &[UnderlayObject]) -> Option<Vec<Option<usize>>> {
        if self.entities.iter().any(|entity| entity.handle.is_some()) {
            return None;
        }
        let kinds = self
            .entities
            .iter()
            .enumerate()
            .filter(|(_, entity)| {
                let head = entity
                    .records
                    .get(1)
                    .map_or(entity.pairs.end, |record| record.0);
                // Not read: in paper space (67 = 1) or hidden by its author (60 = 1, review
                // 2026-11-02 CD-121).
                let left_out = self.pairs[entity.pairs.start..head].iter().any(|pair| {
                    matches!(pair.code, 60 | 67) && self.source[pair.value()].trim_ascii() == b"1"
                });
                !left_out && ObjectKind::from_dxf(&entity.records[0].1).is_some()
            })
            .map(|(index, entity)| (index, entity.records[0].1.as_str()));
        let mut entities = vec![None; objects.len()];
        let mut kinds = kinds.fuse();
        for (index, object) in objects.iter().enumerate() {
            if object.parent.is_some() {
                continue;
            }
            if object.handle != 0 {
                return None;
            }
            let (entity, kind) = kinds.next()?;
            if kind != object.kind.name() {
                return None;
            }
            entities[index] = Some(entity);
        }
        kinds.next().is_none().then_some(entities)
    }

    fn value(&self, index: usize) -> &[u8] {
        self.source[self.pairs[index].value()].trim_ascii()
    }

    fn number(&self, index: usize) -> Result<f64, EditedDxfError> {
        std::str::from_utf8(self.value(index))
            .ok()
            .and_then(|text| text.parse::<f64>().ok())
            .filter(|value| value.is_finite())
            .ok_or(DxfEditRefusal::Malformed.into())
    }

    /// The value of an integer group (a flag, a count, a kind), as the import read it.
    fn integer(&self, index: usize) -> Result<i64, EditedDxfError> {
        std::str::from_utf8(self.value(index))
            .ok()
            .and_then(|text| text.parse::<i64>().ok())
            .ok_or(DxfEditRefusal::Malformed.into())
    }

    /// The entity of the drawing that top-level object `object` of the import is.
    fn entity_of(&self, read: &ReadObjects, object: u32) -> Result<usize, EditedDxfError> {
        let read_by_order = read.by_order.as_ref();
        let index = usize::try_from(object).unwrap_or(usize::MAX);
        let read = read
            .objects
            .get(index)
            .filter(|read| read.parent.is_none())
            .ok_or(DxfEditRefusal::NoHandle { object })?;
        if read.handle == 0 {
            return read_by_order
                .and_then(|entities| entities.get(index).copied().flatten())
                .ok_or(DxfEditRefusal::NoHandle { object }.into());
        }
        self.entity_of_handle(read.handle).ok_or(
            DxfEditRefusal::HandleMissing {
                object,
                handle: read.handle,
            }
            .into(),
        )
    }

    fn write(
        &self,
        lines: &UnderlayLines,
        edits: &UnderlayEdits,
        frame: &Frame,
    ) -> Result<Vec<u8>, EditedDxfError> {
        let objects = &lines.objects().objects;
        let read_count = u32::try_from(objects.len()).unwrap_or(u32::MAX);
        let read = ReadObjects {
            objects,
            layers: &lines.objects().layers,
            by_order: self.entities_by_order(objects),
        };
        let entity_of = |object: u32| self.entity_of(&read, object);
        // Per entity of the drawing: left out, mapped, or kept.
        let mut replaced = vec![None::<Option<Vec<u8>>>; self.entities.len()];
        for &object in edits.removed_objects.iter().filter(|id| **id < read_count) {
            // One the file has deleted too is out already (review 2026-11-06 CD-180).
            match entity_of(object) {
                Ok(entity) => replaced[entity] = Some(None),
                Err(EditedDxfError::Refused(DxfEditRefusal::HandleMissing { .. })) => {}
                Err(error) => return Err(error),
            }
        }
        // A leader read edited is written with its text: the MTEXT it carried goes.
        let carried = |object: u32| {
            let detail = &objects
                .get(usize::try_from(object).unwrap_or(usize::MAX))?
                .detail;
            lines.leader_text(detail)
        };
        for (&object, dimension) in &edits.redimensioned_objects {
            if let (ReadDimension::Leader(_), Some(text)) = (dimension, carried(object))
                && !edits.removed_objects.contains(&object)
            {
                replaced[entity_of(text)?] = Some(None);
            }
        }
        let removed: BTreeSet<u64> = self
            .entities
            .iter()
            .zip(&replaced)
            .filter(|(_, replaced)| matches!(replaced, Some(None)))
            .flat_map(|(entity, _)| entity.pairs.clone())
            .filter(|&index| self.pairs[index].code == 5)
            .filter_map(|index| hex(self.value(index)))
            .collect();
        // Where each moved entity went, by handle; a stretch reshapes it, so it goes apart
        // from everything (review 2026-10-31 CD-80), as a dimension drawn anew goes apart
        // from what it measured and a hatch drawn anew from the boundary it followed.
        let mut moves = Moves::new();
        let moved = edits
            .moved_objects
            .iter()
            .map(|(object, map)| (object, Some(*map)));
        let stretched = (edits.stretched_objects.keys())
            .chain(edits.reshaped_objects.keys())
            .chain(edits.redimensioned_objects.keys())
            .chain(edits.rehatched_objects.keys())
            .map(|object| (object, None));
        for (&object, map) in moved.chain(stretched) {
            if !edits.removed_objects.contains(&object)
                && let Some(handle) = entity_of(object)
                    .ok()
                    .and_then(|entity| self.entities[entity].handle)
            {
                moves.insert(handle, map);
            }
        }
        let detached = self.detached_hatches(&moves);
        let (mut objects_edits, removed) = self.objects_without(
            removed,
            (!moves.is_empty()).then_some(&moves),
            &edits.ungrouped,
        );
        // The handles each entity names no more: the removed, and for a hatch let go of its
        // boundary each the other.
        let names_dropped = |entity: &Entity| match entity.handle.and_then(|h| detached.get(&h)) {
            Some(more) => std::borrow::Cow::Owned(removed.union(more).copied().collect()),
            None => std::borrow::Cow::Borrowed(&removed),
        };
        // The entities kept as they are, without what they named of the removed.
        for (entity, replaced) in self.entities.iter().zip(&mut replaced) {
            if replaced.is_none() {
                *replaced = self
                    .without_removed(entity, &names_dropped(entity))
                    .map(Some);
            }
        }
        let mut handles = self.next_handle;
        let mut blocks = NewBlocks {
            blocks: Vec::new(),
            records: Vec::new(),
            next_dimension: self.next_dimension_block,
        };
        let moved = edits
            .moved_objects
            .iter()
            .map(|(object, map)| (object, *map, false));
        let stretched = (edits.stretched_objects.iter()).map(|(object, map)| (object, *map, true));
        // A polyline reshaped is written with its corners where they are now.
        let corners = edits
            .reshaped_objects
            .iter()
            .map(|(object, points)| (*object, frame.points(points)))
            .collect::<BTreeMap<_, _>>();
        let reshaped = corners.keys().map(|object| (object, IDENTITY, true));
        for (&object, map, stretch) in moved.chain(stretched).chain(reshaped) {
            if edits.removed_objects.contains(&object) {
                continue;
            }
            let entity = entity_of(object)?;
            let names = names_dropped(&self.entities[entity]);
            let map = Mapping {
                map: frame.map(&map),
                stretch,
                removed: &names,
                vertices_minus_z: false,
                follows: !stretch
                    && self.entities[entity]
                        .handle
                        .is_some_and(|handle| !detached.contains_key(&handle)),
                corners: corners.get(&object).map(Vec::as_slice),
            };
            let mapped = self.mapped(object, entity, &map, false, &mut handles, &mut blocks)?;
            replaced[entity] = Some(Some(mapped));
        }
        // A dimension drawn anew keeps its entity, with new points, value and block.
        for (&object, dimension) in &edits.redimensioned_objects {
            if edits.removed_objects.contains(&object) {
                continue;
            }
            let entity = entity_of(object)?;
            let written = match Measured::of(dimension) {
                Ok(measured) => {
                    let head = DimensionHead::Of {
                        entity,
                        copy: false,
                        removed: &names_dropped(&self.entities[entity]),
                    };
                    let (handles, blocks) = (&mut handles, &mut blocks);
                    self.dimension_entity(object, measured, &head, frame, handles, blocks)?
                }
                // Kept in its entity and its MTEXT's, so what names them still does.
                Err(leader) => {
                    let text = carried(object)
                        .and_then(|text| objects.get(usize::try_from(text).unwrap_or(usize::MAX)))
                        .map(|text| text.handle);
                    let own = [self.entities[entity].handle, text.filter(|h| *h != 0)];
                    let layer = read.layer_name(object);
                    let hook = self.leader_hook(entity);
                    self.leader_entities(layer, leader, frame, &mut handles, own, hook)?
                }
            };
            replaced[entity] = Some(Some(written));
        }
        self.style_read(edits, frame, objects, &entity_of, &mut replaced)?;
        if let Some(font) = edits.text_font {
            self.mtexts_without_fonts(&mut replaced)?;
            objects_edits.extend(self.fonts_restyled(font, &removed)?);
        }
        let added = self.added_objects(&read, edits, frame, &removed, &mut handles, &mut blocks)?;
        self.fills_under(&added.fills, &removed, &mut handles, &mut objects_edits);
        // Each group by the handles of its members still there, read or added.
        let groups = (edits.groups.iter())
            .map(|group| {
                (group.iter())
                    .filter(|id| !edits.removed_objects.contains(id))
                    .filter_map(|&id| match id.checked_sub(read_count) {
                        None => entity_of(id).ok().and_then(|at| self.entities[at].handle),
                        Some(_) => added.handles.get(&id).copied(),
                    })
                    .collect::<Vec<_>>()
            })
            .filter(|members| members.len() >= 2)
            .collect::<Vec<_>>();
        self.groups_written(&groups, &mut handles, &mut objects_edits);
        let linetypes = self.linetypes_written(edits, &mut handles);
        let styles = self.text_styles_written(edits, &mut handles);
        objects_edits.extend(self.tables_written([linetypes, styles]));
        Ok(self.spliced(handles, objects_edits, &removed, replaced, added, blocks))
    }

    /// The objects `edits` adds, copied or drawn, as entities: the fills drawn, written at
    /// the start of the ENTITIES section so they lie under the drawing's lines, and the rest,
    /// written at its end. The fills take their handles first, so that every entity added
    /// over them has a higher one ([`Self::fills_under`]).
    fn added_objects(
        &self,
        read: &ReadObjects,
        edits: &UnderlayEdits,
        frame: &Frame,
        removed: &BTreeSet<u64>,
        handles: &mut Option<u64>,
        blocks: &mut NewBlocks,
    ) -> Result<Added, EditedDxfError> {
        let mut added = Added::default();
        let kept: Vec<(&AddedObject, u32)> = edits
            .added
            .iter()
            .zip(added_ids(read.objects, edits))
            .filter(|(_, first)| !edits.removed_objects.contains(first))
            .collect();
        let is_fill = |edit: &AddedObject| {
            matches!(
                edit,
                AddedObject::Drawn {
                    shape: DrawnShape::Hatch { .. },
                    ..
                }
            )
        };
        let (fills, others): (Vec<_>, Vec<_>) =
            kept.into_iter().partition(|(edit, _)| is_fill(edit));
        for (edit, first) in fills.into_iter().chain(others) {
            // Its entity takes the next handle, the first of those it takes.
            added.handles.extend(handles.map(|handle| (first, handle)));
            // With the lineweight and linetype it was given, if any.
            let weigh = |entity: Vec<u8>| self.styled(first, entity, edits, frame);
            match edit {
                AddedObject::Copy { of, map } | AddedObject::Stretched { of, map } => {
                    let entity = self.entity_of(read, *of)?;
                    let map = Mapping {
                        map: frame.map(map),
                        stretch: matches!(edit, AddedObject::Stretched { .. }),
                        removed,
                        vertices_minus_z: false,
                        follows: false,
                        corners: None,
                    };
                    let mapped = self.mapped(*of, entity, &map, true, handles, blocks)?;
                    let mapped =
                        self.copied_attributes(mapped, read.objects, *of, first, edits, frame)?;
                    added.over.extend(weigh(mapped)?);
                }
                AddedObject::Reshaped { of, points_mm } => {
                    let entity = self.entity_of(read, *of)?;
                    let corners = frame.points(points_mm);
                    let map = Mapping {
                        map: IDENTITY,
                        stretch: true,
                        removed,
                        vertices_minus_z: false,
                        follows: false,
                        corners: Some(&corners),
                    };
                    let mapped = self.mapped(*of, entity, &map, true, handles, blocks)?;
                    added.over.extend(weigh(mapped)?);
                }
                AddedObject::Drawn { layer, shape } => {
                    // A HATCH takes one handle, the next.
                    let handle = *handles;
                    let mut drawn = self.drawn(layer, shape, frame, handles)?;
                    // Drawn in a pattern, it is in its layer's color, not the see-through
                    // grey of a solid fill.
                    if (edits.rehatched_objects.get(&first))
                        .is_some_and(|hatch| hatch.pattern.is_some())
                    {
                        drawn = weights::without_group(&drawn, 62)?;
                        drawn = weights::without_group(&drawn, 440)?;
                    }
                    let drawn = weigh(drawn)?;
                    if is_fill(edit) {
                        added.under.extend(drawn);
                        added.fills.extend(handle);
                    } else {
                        added.over.extend(drawn);
                    }
                }
                AddedObject::Dimension { layer, dimension } => {
                    let head = DimensionHead::New(layer);
                    let dimension = Measured::Linear(dimension);
                    let written =
                        self.dimension_entity(first, dimension, &head, frame, handles, blocks)?;
                    added.over.extend(weigh(written)?);
                }
                AddedObject::Angular { layer, dimension } => {
                    let head = DimensionHead::New(layer);
                    let dimension = Measured::Angular(dimension);
                    let written =
                        self.dimension_entity(first, dimension, &head, frame, handles, blocks)?;
                    added.over.extend(weigh(written)?);
                }
                AddedObject::Radial { layer, dimension } => {
                    let head = DimensionHead::New(layer);
                    let dimension = Measured::Radial(dimension);
                    let written =
                        self.dimension_entity(first, dimension, &head, frame, handles, blocks)?;
                    added.over.extend(weigh(written)?);
                }
                AddedObject::Elevation { layer, mark } => {
                    let head = DimensionHead::New(layer);
                    let dimension = Measured::Elevation(mark);
                    let written =
                        self.dimension_entity(first, dimension, &head, frame, handles, blocks)?;
                    added.over.extend(weigh(written)?);
                }
                AddedObject::Leader { layer, leader } => {
                    let none = [None; 2];
                    let written =
                        self.leader_entities(layer, leader, frame, handles, none, [false; 2])?;
                    added.over.extend(weigh(written)?);
                }
                AddedObject::Redimensioned { of, dimension } => {
                    let entity = self.entity_of(read, *of)?;
                    let written = match Measured::of(dimension) {
                        Ok(measured) => {
                            let head = DimensionHead::Of {
                                entity,
                                copy: true,
                                removed,
                            };
                            self.dimension_entity(*of, measured, &head, frame, handles, blocks)?
                        }
                        Err(leader) => {
                            let (layer, hook) = (read.layer_name(*of), self.leader_hook(entity));
                            self.leader_entities(layer, leader, frame, handles, [None; 2], hook)?
                        }
                    };
                    added.over.extend(weigh(written)?);
                }
            }
        }
        Ok(added)
    }

    /// The drawing with each entity `replaced` (left out where `None`), `added` before the
    /// first entity and after the last, the new blocks and their records, and the handle
    /// seed past `handles`.
    fn spliced(
        &self,
        handles: Option<u64>,
        objects_edits: ObjectEdits,
        removed: &BTreeSet<u64>,
        replaced: Vec<Option<Option<Vec<u8>>>>,
        added: Added,
        blocks: NewBlocks,
    ) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.source.len() + added.under.len() + added.over.len());
        let mut copied = 0;
        let mut splice = |out: &mut Vec<u8>, range: Range<usize>, with: &[u8]| {
            out.extend_from_slice(&self.source[copied..range.start]);
            out.extend_from_slice(with);
            copied = range.end;
        };
        let mut edits_at = Vec::new();
        if let (Some(index), Some(next)) = (self.handseed, handles)
            && handles != self.next_handle
        {
            let mut value = format!("{next:X}").into_bytes();
            value.extend_from_slice(self.eol);
            let pair = &self.pairs[index];
            edits_at.push((pair.value().start..pair.end(), value));
        }
        if let (Some(index), Some(name)) = (self.code_page_value, &self.code_page_renamed) {
            let mut value = name.clone().into_bytes();
            value.extend_from_slice(self.eol);
            let pair = &self.pairs[index];
            edits_at.push((pair.value().start..pair.end(), value));
        }
        edits_at.extend(objects_edits);
        edits_at.extend(self.blocks_without(removed));
        // Before the first entity's own edit, which starts where it goes in: the sort below
        // keeps the order of edits starting at one place.
        let start = self.pairs[self.entities_start].start();
        edits_at.push((start..start, added.under));
        for (entity, replaced) in self.entities.iter().zip(replaced) {
            if let Some(replaced) = replaced {
                let range =
                    self.pairs[entity.pairs.start].start()..self.pairs[entity.pairs.end - 1].end();
                edits_at.push((range, replaced.unwrap_or_default()));
            }
        }
        let end = self.pairs[self.entities_end].start();
        edits_at.push((end..end, added.over));
        // A dimension's block is found only in the BLOCKS section, so when blocks were
        // added there is one.
        if let Some(index) = self.blocks_end
            && !blocks.blocks.is_empty()
        {
            let at = self.pairs[index].start();
            edits_at.push((at..at, blocks.blocks));
        }
        if let Some((index, _)) = self.block_records
            && !blocks.records.is_empty()
        {
            let at = self.pairs[index].start();
            edits_at.push((at..at, blocks.records));
        }
        // What is inserted where another edit starts goes before it.
        edits_at.sort_by_key(|(range, _)| (range.start, range.end));
        for (range, with) in edits_at {
            splice(&mut out, range, &with);
        }
        out.extend_from_slice(&self.source[copied..]);
        out
    }

    /// For each associative hatch with a boundary it follows moved apart from it
    /// ([`Moves`]), the handles each of them names no more: the hatch its boundaries, and
    /// they the hatch as a reactor. The hatch keeps its fill where it lies and follows
    /// nothing (review 2026-10-31 CD-80); moved together they stay as they are (review
    /// 2026-11-01 CD-105).
    fn detached_hatches(&self, moves: &Moves) -> BTreeMap<u64, BTreeSet<u64>> {
        let mut detached = BTreeMap::<u64, BTreeSet<u64>>::new();
        for entity in &self.entities {
            let Some(hatch) = entity.handle.filter(|_| entity.records[0].1 == "HATCH") else {
                continue;
            };
            let end = entity
                .records
                .get(1)
                .map_or(entity.pairs.end, |record| record.0);
            let (mut associative, mut boundaries, mut sources) = (None, false, Vec::new());
            for index in entity.pairs.start..end {
                match self.pairs[index].code {
                    71 if associative.is_none() => associative = Some(self.value(index) == b"1"),
                    97 => boundaries = true,
                    330 if boundaries => sources.extend(hex(self.value(index))),
                    _ => {}
                }
            }
            if associative == Some(true)
                && sources.iter().any(|source| apart(moves, hatch, *source))
            {
                for source in &sources {
                    detached.entry(*source).or_default().insert(hatch);
                }
                detached.entry(hatch).or_default().extend(sources);
            }
        }
        detached
    }

    /// The OBJECTS section rewritten without the records `removed` (by handle) owned, as
    /// a removed entity's extension dictionary, and without every reference to them: a
    /// group's member, a reactor, a dictionary entry with its key, a draw-order entry with
    /// its sort handle (review 2026-10-29 CD-60). A dimension association measuring a
    /// removed entity goes too (CD-68), and one whose dimension and measured entity were
    /// moved `apart` (review 2026-10-31 CD-80). A record of a structure not known here, an
    /// application's XRECORD, keeps the places of its data: a removed handle in it is
    /// written as 0 (CD-81). Each item replaces a byte range; the handles removed come back
    /// with those of the records left out. A GROUP `emptied` names, one ended in Kečup,
    /// is kept without members (Peťo 2026-12-08, bod 15); its members keep it as a
    /// reactor, which AutoCAD's audit takes off.
    fn objects_without(
        &self,
        mut removed: BTreeSet<u64>,
        moves: Option<&Moves>,
        emptied: &BTreeSet<u64>,
    ) -> (ObjectEdits, BTreeSet<u64>) {
        let Some(end) = self.objects_end else {
            return (Vec::new(), removed);
        };
        if removed.is_empty() && moves.is_none() && emptied.is_empty() {
            return (Vec::new(), removed);
        }
        let records: Vec<Range<usize>> = self
            .objects
            .iter()
            .enumerate()
            .map(|(at, &start)| start..self.objects.get(at + 1).copied().unwrap_or(end))
            .collect();
        let handle_of = |record: &Range<usize>, code: i32| -> Option<u64> {
            let mut in_group = false;
            record.clone().find_map(|index| {
                let pair = &self.pairs[index];
                if pair.code == 102 {
                    in_group = self.value(index).starts_with(b"{");
                }
                (!in_group && pair.code == code)
                    .then(|| hex(self.value(index)))
                    .flatten()
            })
        };
        let mut dropped = vec![false; records.len()];
        loop {
            let mut changed = false;
            for (record, dropped) in records.iter().zip(&mut dropped) {
                let association = self.value(record.start).eq_ignore_ascii_case(b"DIMASSOC");
                let measured = || {
                    record
                        .clone()
                        .filter(|index| self.pairs[*index].code == 331)
                        .filter_map(|index| hex(self.value(index)))
                };
                let measures_removed = || association && measured().any(|h| removed.contains(&h));
                // The dimension: the first 330 of its AcDbDimAssoc data.
                let dimension = || {
                    let data = record.clone().find(|index| {
                        self.pairs[*index].code == 100
                            && self.value(*index).eq_ignore_ascii_case(b"AcDbDimAssoc")
                    })?;
                    (data..record.end)
                        .find(|index| self.pairs[*index].code == 330)
                        .and_then(|index| hex(self.value(index)))
                };
                let moved_apart = || {
                    association
                        && moves.zip(dimension()).is_some_and(|(moves, dimension)| {
                            measured().any(|measured| apart(moves, dimension, measured))
                        })
                };
                if !*dropped
                    && (handle_of(record, 330).is_some_and(|owner| removed.contains(&owner))
                        || measures_removed()
                        || moved_apart())
                {
                    *dropped = true;
                    changed = true;
                    removed.extend(handle_of(record, 5));
                }
            }
            if !changed {
                break;
            }
        }
        let mut edits = Vec::new();
        for (record, dropped) in records.iter().zip(dropped) {
            let bytes = self.pairs[record.start].start()..self.pairs[record.end - 1].end();
            if dropped {
                edits.push((bytes, Vec::new()));
                continue;
            }
            // Records whose references Kečup knows the structure of: a member, an entry or
            // a draw-order pair can go. In others only a reactor group can lose a member.
            let known = {
                let kind = self.value(record.start);
                [
                    b"GROUP".as_slice(),
                    b"DICTIONARY",
                    b"ACDBDICTIONARYWDFLT",
                    b"SORTENTSTABLE",
                ]
                .iter()
                .any(|known| kind.eq_ignore_ascii_case(known))
            };
            let mut skip = vec![false; record.len()];
            let mut nulled = vec![false; record.len()];
            let mut in_group = false;
            let empty = self.value(record.start).eq_ignore_ascii_case(b"GROUP")
                && handle_of(record, 5).is_some_and(|handle| emptied.contains(&handle));
            for (at, index) in record.clone().enumerate() {
                let code = self.pairs[index].code;
                if code == 102 {
                    in_group = self.value(index).starts_with(b"{");
                }
                if empty && code == 340 && !in_group {
                    skip[at] = true;
                    continue;
                }
                if !(330..=369).contains(&code)
                    || !hex(self.value(index)).is_some_and(|handle| removed.contains(&handle))
                {
                    continue;
                }
                if !known && !in_group {
                    nulled[at] = true;
                    continue;
                }
                skip[at] = true;
                let previous = index.checked_sub(1).filter(|i| *i > record.start);
                if let Some(previous) = previous
                    && matches!(code, 350 | 360)
                    && self.pairs[previous].code == 3
                {
                    skip[previous - record.start] = true;
                }
                if code == 331 && self.pairs.get(index + 1).is_some_and(|next| next.code == 5) {
                    skip[at + 1] = true;
                }
            }
            if skip.iter().chain(&nulled).any(|changed| *changed) {
                let mut kept = Vec::new();
                for ((index, skip), nulled) in record.clone().zip(skip).zip(nulled) {
                    let pair = &self.pairs[index];
                    if nulled {
                        let value = pair.value();
                        kept.extend_from_slice(&self.source[pair.start()..value.start]);
                        kept.push(b'0');
                        kept.extend_from_slice(&self.source[value.end..pair.end()]);
                    } else if !skip {
                        kept.extend_from_slice(&self.source[pair.start()..pair.end()]);
                    }
                }
                edits.push((bytes, kept));
            }
        }
        (edits, removed)
    }

    /// The entity `entity`, of object `object`, mapped by `map`, of the drawing's units;
    /// with `copy` a copy, with handles of its own from `handles`. A dimension draws a
    /// block mapped as it is, added to `blocks`.
    fn mapped(
        &self,
        object: u32,
        entity: usize,
        map: &Mapping,
        copy: bool,
        handles: &mut Option<u64>,
        blocks: &mut NewBlocks,
    ) -> Result<Vec<u8>, EditedDxfError> {
        let entity = &self.entities[entity];
        let mut out = Vec::new();
        let primary = if copy { take_handle(handles) } else { None };
        let mut map = *map;
        for (index, (start, record)) in entity.records.iter().enumerate() {
            let end = entity
                .records
                .get(index + 1)
                .map_or(entity.pairs.end, |next| next.0);
            if index == 0 && record == "POLYLINE" {
                map.vertices_minus_z = self.extrusion_z(*start..end)?.is_some_and(|z| z < 0.0);
            }
            let own = match (copy, index) {
                (false, _) => None,
                (true, 0) => primary,
                (true, _) => take_handle(handles),
            };
            let mut mapped = self.mapped_record(object, record, *start..end, &map)?;
            self.drop_references(record, &mut mapped, map.removed);
            if copy && record == "LEADER" {
                self.without_annotation(&mut mapped);
            }
            if record == "DIMENSION" {
                self.dimension_block(object, &mut mapped, &map.map, handles, blocks)?;
            }
            let copy = copy.then_some((own, primary, entity.handle));
            self.write_record(&mut out, &mapped, copy);
        }
        Ok(out)
    }

    /// The records of the blocks, layouts among them, that name any of the `removed`
    /// handles, each written without them as an entity of model space is
    /// ([`Self::drop_references`]; review 2026-10-31 P3). Each item replaces a byte range.
    fn blocks_without(&self, removed: &BTreeSet<u64>) -> Vec<(Range<usize>, Vec<u8>)> {
        let mut edits = Vec::new();
        if removed.is_empty() {
            return edits;
        }
        for block in &self.blocks {
            let Some(endblk) = block.endblk else {
                continue;
            };
            let starts = (block.start..endblk)
                .filter(|&index| self.pairs[index].code == 0)
                .collect::<Vec<_>>();
            for (at, &start) in starts.iter().enumerate() {
                let end = starts.get(at + 1).copied().unwrap_or(endblk);
                let names = (start..end).any(|index| {
                    (330..=369).contains(&self.pairs[index].code)
                        && hex(self.value(index)).is_some_and(|handle| removed.contains(&handle))
                });
                if !names {
                    continue;
                }
                let kind = String::from_utf8_lossy(self.value(start)).to_ascii_uppercase();
                let mut pairs = (start..end).map(Out::Raw).collect::<Vec<_>>();
                self.drop_references(&kind, &mut pairs, removed);
                let mut out = Vec::new();
                self.write_record(&mut out, &pairs, None);
                edits.push((self.pairs[start].start()..self.pairs[end - 1].end(), out));
            }
        }
        edits
    }

    /// A copy of the leader `record` without the annotation of the original (group 340),
    /// made without one (group 73 = 3), so two leaders never claim one note (review
    /// 2026-10-31 P3).
    fn without_annotation(&self, record: &mut [Out]) {
        for out in record.iter_mut() {
            let index = match out {
                Out::Raw(index) | Out::Set(index, _) => *index,
                Out::New(..) | Out::Drop => continue,
            };
            match self.pairs[index].code {
                340 => *out = Out::Drop,
                73 => *out = Out::Set(index, "3".to_owned()),
                _ => {}
            }
        }
    }

    /// The entity `entity` as read without what it names of the `removed` handles, if it
    /// names any (review 2026-10-29 CD-68).
    fn without_removed(&self, entity: &Entity, removed: &BTreeSet<u64>) -> Option<Vec<u8>> {
        let names = entity.pairs.clone().any(|index| {
            self.misowned.contains(&index)
                || (330..=369).contains(&self.pairs[index].code)
                    && hex(self.value(index)).is_some_and(|handle| removed.contains(&handle))
        });
        if !names {
            return None;
        }
        let mut out = Vec::new();
        for (index, (start, record)) in entity.records.iter().enumerate() {
            let end = entity
                .records
                .get(index + 1)
                .map_or(entity.pairs.end, |next| next.0);
            let mut pairs = (*start..end).map(Out::Raw).collect::<Vec<_>>();
            self.drop_references(record, &mut pairs, removed);
            self.write_record(&mut out, &pairs, None);
        }
        Some(out)
    }

    /// Leaves out of `record` (one record of kind `kind`) each reference to the `removed`
    /// handles, as a reactor, and a reactor group left empty. A hatch bounded by a removed
    /// entity keeps its fill: its count of boundary objects goes down, and with none left
    /// it is no longer associative (review 2026-10-29 CD-68).
    fn drop_references(&self, kind: &str, record: &mut [Out], removed: &BTreeSet<u64>) {
        let hatch = kind == "HATCH";
        let leader = kind == "LEADER";
        let mut sources = None::<(usize, usize, u64)>;
        let mut associative = None::<(usize, usize)>;
        // A leader whose annotation (group 340) was removed has none (group 73 = 3), as
        // a copy of one (review 2026-11-01 CD-103).
        let mut annotation = None::<(usize, usize)>;
        let mut annotation_dropped = false;
        let (mut dropped, mut kept) = (false, false);
        let mut group = None::<usize>;
        for at in 0..record.len() {
            let index = match &record[at] {
                Out::Raw(index) | Out::Set(index, _) => *index,
                Out::New(..) | Out::Drop => continue,
            };
            let code = self.pairs[index].code;
            let value = self.value(index);
            match code {
                102 if value.starts_with(b"{") => group = Some(at),
                102 => {
                    // A group of which every member was left out goes with them.
                    if let Some(start) = group.take()
                        && record[start + 1..at]
                            .iter()
                            .all(|out| matches!(out, Out::Drop))
                        && at > start + 1
                    {
                        record[start] = Out::Drop;
                        record[at] = Out::Drop;
                    }
                }
                71 if hatch => associative = Some((at, index)),
                73 if leader => annotation = Some((at, index)),
                97 if hatch => {
                    let count = std::str::from_utf8(value)
                        .ok()
                        .and_then(|count| count.trim().parse().ok());
                    sources = count.map(|count| (at, index, count));
                }
                _ => {}
            }
            if !(330..=369).contains(&code) {
                continue;
            }
            let Some(handle) = hex(value) else {
                continue;
            };
            let source = hatch && code == 330 && sources.is_some();
            if !removed.contains(&handle) {
                kept |= source;
                continue;
            }
            record[at] = Out::Drop;
            dropped |= source;
            annotation_dropped |= leader && code == 340;
            if source && let Some((at, index, count)) = sources.as_mut() {
                *count = count.saturating_sub(1);
                record[*at] = Out::Set(*index, count.to_string());
            }
        }
        if dropped
            && !kept
            && let Some((at, index)) = associative
        {
            record[at] = Out::Set(index, "0".to_owned());
        }
        if annotation_dropped && let Some((at, index)) = annotation {
            record[at] = Out::Set(index, "3".to_owned());
        }
    }

    /// The block the dimension `record` draws, mapped by `map` as a new block of its own
    /// added to `blocks`, which `record` then names: a block name says where it is drawn,
    /// so neither a moved nor a copied dimension can keep the one it was read with.
    fn dimension_block(
        &self,
        object: u32,
        record: &mut [Out],
        map: &Affine,
        handles: &mut Option<u64>,
        blocks: &mut NewBlocks,
    ) -> Result<(), EditedDxfError> {
        let not_mappable = || DxfEditRefusal::NotMappable {
            object,
            kind: "DIMENSION".to_owned(),
        };
        let (at, index) = record
            .iter()
            .enumerate()
            .find_map(|(at, out)| match out {
                Out::Raw(index) if self.pairs[*index].code == 2 => Some((at, *index)),
                _ => None,
            })
            .ok_or_else(not_mappable)?;
        let wanted = String::from_utf8_lossy(self.value(index)).to_ascii_uppercase();
        let block = self
            .blocks
            .iter()
            .find(|block| block.name == wanted)
            .ok_or_else(not_mappable)?;
        let endblk = block.endblk.ok_or(DxfEditRefusal::Malformed)?;
        let next_record = |from: usize| {
            (from + 1..self.pairs.len())
                .find(|index| self.pairs[*index].code == 0)
                .ok_or(DxfEditRefusal::Malformed)
        };
        let name = format!("*D{}", blocks.next_dimension);
        blocks.next_dimension = blocks.next_dimension.saturating_add(1);
        let old_owner = block.owner.as_deref().and_then(hex);
        // Its block record, in the drawings that have them.
        let new_owner = self.block_record(&name, handles, blocks);
        let copy = |handles: &mut Option<u64>| Some((take_handle(handles), new_owner, old_owner));
        // The BLOCK, named anew, its base point turned as the clone point (group 12) of
        // the dimension is, while its entities are mapped whole: what the block draws
        // then lies where the map puts it (review 2026-10-31 P3); its ENDBLK.
        let header = block.start..next_record(block.start)?;
        let base_of = |code: i32| header.clone().find(|&index| self.pairs[index].code == code);
        let base = match (base_of(10), base_of(20)) {
            (Some(x), Some(y)) => Some(([x, y], [self.number(x)?, self.number(y)?])),
            _ => None,
        };
        let [[a, b, _], [c, d, _]] = *map;
        let named = header
            .clone()
            .map(|index| match (self.pairs[index].code, base) {
                (2 | 3, _) => Out::Set(index, name.clone()),
                (10, Some((at, [x, y]))) if at[0] == index => {
                    Out::Set(index, number(a * x + b * y))
                }
                (20, Some((at, [x, y]))) if at[1] == index => {
                    Out::Set(index, number(c * x + d * y))
                }
                _ => Out::Raw(index),
            })
            .collect::<Vec<_>>();
        self.write_record(&mut blocks.blocks, &named, copy(handles));
        let mut start = header.end;
        let mut mapping = Mapping {
            map: *map,
            stretch: false,
            removed: &BTreeSet::new(),
            vertices_minus_z: false,
            follows: false,
            corners: None,
        };
        while start < endblk {
            let end = next_record(start)?;
            let kind = String::from_utf8_lossy(self.value(start)).to_ascii_uppercase();
            if kind == "POLYLINE" {
                mapping.vertices_minus_z = self.extrusion_z(start..end)?.is_some_and(|z| z < 0.0);
            }
            let mapped = self.mapped_record(object, &kind, start..end, &mapping)?;
            self.write_record(&mut blocks.blocks, &mapped, copy(handles));
            start = end;
        }
        let tail = (endblk..next_record(endblk)?)
            .map(Out::Raw)
            .collect::<Vec<_>>();
        self.write_record(&mut blocks.blocks, &tail, copy(handles));
        record[at] = Out::Set(index, name);
        Ok(())
    }

    /// Writes the pair of `code` and `value` to `out`.
    fn push_pair(&self, out: &mut Vec<u8>, code: i32, value: &[u8]) {
        out.extend_from_slice(format!("{code:>3}").as_bytes());
        out.extend_from_slice(self.eol);
        out.extend_from_slice(value);
        out.extend_from_slice(self.eol);
    }

    /// The Z of the extrusion of the record of pairs `pairs`, if it has one, as an entity
    /// flat in the plan has: ±1 (review 2026-10-29 CD-69).
    fn extrusion_z(&self, pairs: Range<usize>) -> Result<Option<f64>, EditedDxfError> {
        let mut z = None;
        for index in pairs.take_while(|index| self.pairs[*index].code < 1000) {
            match self.pairs[index].code {
                210 | 220 if self.number(index)?.abs() > NEGLIGIBLE => {
                    return Ok(Some(f64::NAN));
                }
                230 => z = Some(self.number(index)?),
                _ => {}
            }
        }
        Ok(z)
    }

    /// Whether the record `record` of pairs `pairs` has its points in an object coordinate
    /// system of extrusion −Z, where x is the world's −x; a VERTEX has that of its
    /// POLYLINE, `vertices_minus_z`. An entity whose points are the world's has none; one
    /// of another extrusion is refused, as the import refuses it.
    fn in_mirrored_ocs(
        &self,
        object: u32,
        record: &str,
        pairs: Range<usize>,
        vertices_minus_z: bool,
    ) -> Result<bool, EditedDxfError> {
        let not_mappable = || DxfEditRefusal::NotMappable {
            object,
            kind: record.to_owned(),
        };
        let minus_z = match self.extrusion_z(pairs)? {
            None => record == "VERTEX" && vertices_minus_z,
            Some(z) if (z - 1.0).abs() <= NEGLIGIBLE => false,
            Some(z) if (z + 1.0).abs() <= NEGLIGIBLE => true,
            Some(_) => return Err(not_mappable().into()),
        };
        match record {
            _ if !minus_z => Ok(false),
            "LINE" | "POINT" | "ELLIPSE" | "SPLINE" | "MTEXT" => Ok(false),
            "CIRCLE" | "ARC" | "LWPOLYLINE" | "POLYLINE" | "VERTEX" | "TEXT" | "ATTRIB"
            | "ATTDEF" | "INSERT" | "HATCH" | "MPOLYGON" => Ok(true),
            _ => Err(not_mappable().into()),
        }
    }

    /// The pairs of one record mapped by `map`.
    fn mapped_record(
        &self,
        object: u32,
        record: &str,
        pairs: Range<usize>,
        mapping: &Mapping,
    ) -> Result<Vec<Out>, EditedDxfError> {
        let not_mappable = || DxfEditRefusal::NotMappable {
            object,
            kind: record.to_owned(),
        };
        let rules = Rules::of(record).ok_or_else(not_mappable)?;
        if mapping.stretch && !STRETCHED_RECORDS.contains(&record) {
            return Err(not_mappable().into());
        }
        let ocs = self.in_mirrored_ocs(object, record, pairs.clone(), mapping.vertices_minus_z)?;
        let flipped;
        let map = if ocs {
            // Mapped in the object coordinate system: its x is the world's −x.
            let [[a, b, x], [c, d, y]] = mapping.map;
            flipped = [[a, 0.0 - b, 0.0 - x], [0.0 - c, d, y]];
            &flipped
        } else {
            &mapping.map
        };
        // A text reads from left to right in the world, not in its own system.
        let readable = |rotation: f64| {
            use std::f64::consts::PI;
            if ocs {
                PI - readable_rotation(&mapping.map, PI - rotation)
            } else {
                readable_rotation(map, rotation)
            }
        };
        let [[a, b, _], [c, d, _]] = *map;
        let scale = (a * d - b * c).abs().sqrt();
        // A stretched line keeps its widths.
        let length_scale = if mapping.stretch { 1.0 } else { scale };
        let mirrored = a * d - b * c < 0.0;
        let turn_deg = c.atan2(a).to_degrees();
        let indices = pairs.clone().collect::<Vec<_>>();
        // Groups of extended data are the application's own.
        let own = indices
            .iter()
            .position(|index| self.pairs[*index].code >= 1000)
            .map_or(&indices[..], |end| &indices[..end]);
        let code_of = |index: usize| self.pairs[index].code;
        // A multi-line attribute's text follows group 101 with the groups of an MTEXT.
        let embedded = matches!(record, "ATTRIB" | "ATTDEF")
            .then(|| own.iter().position(|index| code_of(*index) == 101))
            .flatten();
        let mtext = Rules::of("MTEXT").ok_or_else(not_mappable)?;
        let main = embedded.map_or(own, |start| &own[..start]);
        let number_of = |code: i32| -> Result<Option<f64>, EditedDxfError> {
            main.iter()
                .find(|index| code_of(**index) == code)
                .map(|index| self.number(*index))
                .transpose()
        };
        let dimension_kind = || -> Result<i64, EditedDxfError> {
            main.iter()
                .find(|index| code_of(**index) == 70)
                .map_or(Ok(0), |index| self.integer(*index))
        };
        if rules.insert && mirrored {
            let many = |code| number_of(code).map(|count| count.is_some_and(|count| count > 1.0));
            if many(70)? || many(71)? {
                return Err(not_mappable().into());
            }
        }
        let mut out = indices
            .iter()
            .map(|index| Out::Raw(*index))
            .collect::<Vec<_>>();
        let position = |code: i32| main.iter().position(|index| code_of(*index) == code);
        let groups = GroupMap {
            map,
            rules: &rules,
            mtext: &mtext,
            embedded,
            scale,
            length_scale,
            mirrored,
            turn_deg,
            readable: &readable,
        };
        self.map_groups(own, &mut out, &groups)?;
        // A mirrored text slants the other way.
        if mirrored
            && matches!(record, "TEXT" | "ATTRIB" | "ATTDEF")
            && let Some(at) = position(51)
        {
            let slant = (0.0 - self.number(own[at])?).rem_euclid(360.0);
            out[at] = Out::Set(own[at], number(slant));
        }
        self.map_extended_data(
            &indices[own.len()..],
            &mut out[own.len()..],
            &mapping.map,
            length_scale,
        )?;
        if rules.dimension
            && let Some(at) = position(42)
            && !matches!(dimension_kind()? & 7, 2 | 5)
        {
            out[at] = Out::Set(own[at], number(self.number(own[at])? * scale));
        }
        if rules.hatch {
            let how = HatchMap {
                turn: turn_deg,
                mirrored,
                scale,
                follows: mapping.follows,
            };
            self.map_hatch(own, &mut out, map, how)?;
        }
        self.map_arc_angles(&rules, own, main, &mut out, turn_deg, mirrored)?;
        self.map_placement(own, main, &mut out, &groups)?;
        if let Some(corners) = mapping.corners {
            self.set_corners(own, &mut out, corners, ocs)
                .ok_or_else(not_mappable)?;
        }
        Ok(out)
    }

    /// The vertices (groups 10 and 20) of the LWPOLYLINE `own` set to `corners` in `out`,
    /// the first repeated at their end when it is closed; `None` when it is seen from below,
    /// has an arc (a bulge) or has another number of vertices: the drawing was changed since
    /// it was read.
    fn set_corners(
        &self,
        own: &[usize],
        out: &mut [Out],
        corners: &[[f64; 2]],
        ocs: bool,
    ) -> Option<()> {
        let code_of = |at: usize| self.pairs[own[at]].code;
        let arc = (0..own.len())
            .filter(|at| code_of(*at) == 42)
            .any(|at| self.number(own[at]).map_or(true, |bulge| bulge != 0.0));
        let closed = (0..own.len())
            .find(|at| code_of(*at) == 70)
            .and_then(|at| self.integer(own[at]).ok())
            .is_some_and(|flags| flags & 1 != 0);
        let vertices = (0..own.len())
            .filter(|at| code_of(*at) == 10 && own.get(at + 1).is_some())
            .filter(|at| code_of(at + 1) == 20)
            .collect::<Vec<_>>();
        let repeated = usize::from(closed);
        if ocs || arc || vertices.len() + repeated != corners.len() {
            return None;
        }
        for (at, [x, y]) in vertices.into_iter().zip(corners) {
            out[at] = Out::Set(own[at], number(*x));
            out[at + 1] = Out::Set(own[at + 1], number(*y));
        }
        Some(())
    }

    /// A text's rotation turned to read from left to right, and an insert's scales and
    /// rotation, set in `out` or added after the group they follow.
    fn map_placement(
        &self,
        own: &[usize],
        main: &[usize],
        out: &mut Vec<Out>,
        groups: &GroupMap,
    ) -> Result<(), EditedDxfError> {
        let code_of = |index: usize| self.pairs[index].code;
        let position = |code: i32| main.iter().position(|index| code_of(*index) == code);
        let number_of = |code: i32| -> Result<Option<f64>, EditedDxfError> {
            main.iter()
                .find(|index| code_of(**index) == code)
                .map(|index| self.number(*index))
                .transpose()
        };
        // A group the record lacks goes after the group `after`, in the order set.
        let mut new = Vec::new();
        let mut set = |out: &mut Vec<Out>, code: i32, after: i32, value: f64| {
            if let Some(at) = position(code) {
                out[at] = Out::Set(own[at], number(value));
            } else if let Some(at) = position(after) {
                new.push((at, Out::New(code, number(value))));
            }
        };
        if let Some(code) = groups.rules.rotation
            && !(groups.rules.direction.is_some() && position(11).is_some())
        {
            let rotation = number_of(code)?.unwrap_or(0.0).to_radians();
            let turned = (groups.readable)(rotation).to_degrees().rem_euclid(360.0);
            set(out, code, 40, turned);
        }
        if groups.rules.insert {
            let sx = number_of(41)?.unwrap_or(1.0);
            let sy = number_of(42)?.unwrap_or(1.0);
            let rotation = number_of(50)?.unwrap_or(0.0);
            let (rotation, sy) = if groups.mirrored {
                (groups.turn_deg - rotation, 0.0 - sy)
            } else {
                (groups.turn_deg + rotation, sy)
            };
            let anchor = if position(30).is_some() { 30 } else { 20 };
            set(out, 41, anchor, sx * groups.scale);
            set(out, 42, anchor, sy * groups.scale);
            set(out, 50, anchor, rotation.rem_euclid(360.0));
        }
        // From the last place back, so the places before stay where they are.
        new.sort_by_key(|(at, _)| *at);
        for (at, pair) in new.into_iter().rev() {
            out.insert(at + 1, pair);
        }
        Ok(())
    }

    /// Each group of `own` that is a point, vector, length, bulge or angle, mapped into `out`.
    fn map_groups(
        &self,
        own: &[usize],
        out: &mut [Out],
        groups: &GroupMap,
    ) -> Result<(), EditedDxfError> {
        let [[a, b, _], [c, d, _]] = *groups.map;
        let code_of = |index: usize| self.pairs[index].code;
        let mut skip = 0;
        for (at, &index) in own.iter().enumerate() {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let rules = if groups.embedded.is_some_and(|start| at > start) {
                groups.mtext
            } else {
                groups.rules
            };
            let code = code_of(index);
            let next = own
                .get(at + 1)
                .copied()
                .filter(|next| code_of(*next) == code + 10);
            if rules.points.contains(&code) || rules.vectors.contains(&code) {
                let next = next.ok_or(DxfEditRefusal::Malformed)?;
                let point = [self.number(index)?, self.number(next)?];
                let [x, y] = if rules.points.contains(&code) {
                    apply(groups.map, point)
                } else {
                    [a * point[0] + b * point[1], c * point[0] + d * point[1]]
                };
                let [x, y] = if rules.direction == Some(code) {
                    let turned = (groups.readable)(point[1].atan2(point[0]));
                    let length = x.hypot(y);
                    [length * turned.cos(), length * turned.sin()]
                } else {
                    [x, y]
                };
                out[at] = Out::Set(index, number(x));
                out[at + 1] = Out::Set(next, number(y));
                skip = 1;
            } else if rules.lengths.contains(&code) {
                out[at] = Out::Set(index, number(self.number(index)? * groups.length_scale));
            } else if code == 42 && rules.bulge && groups.mirrored {
                out[at] = Out::Set(index, number(0.0 - self.number(index)?));
            } else if rules.angles.contains(&code) {
                let angle = turned(self.number(index)?, groups.turn_deg, groups.mirrored);
                out[at] = Out::Set(index, number(angle));
            }
        }
        Ok(())
    }

    /// The start and end angles of an arc, and of a mirrored ellipse, turned (and swapped when
    /// mirrored) into `out`, keeping the range they span.
    fn map_arc_angles(
        &self,
        rules: &Rules,
        own: &[usize],
        main: &[usize],
        out: &mut [Out],
        turn_deg: f64,
        mirrored: bool,
    ) -> Result<(), EditedDxfError> {
        let position = |code: i32| {
            main.iter()
                .position(|index| self.pairs[*index].code == code)
        };
        if rules.arc
            && let (Some(start), Some(end)) = (position(50), position(51))
        {
            let [from, to] = [start, end].map(|at| self.number(own[at]));
            let (from, to) = (from?, to?);
            let (from, to) = if mirrored {
                (turn_deg - to, turn_deg - from)
            } else {
                (turn_deg + from, turn_deg + to)
            };
            let (from, to) = arc_angles(from, to, 360.0);
            out[start] = Out::Set(own[start], number(from));
            out[end] = Out::Set(own[end], number(to));
        }
        if rules.ellipse
            && mirrored
            && let (Some(start), Some(end)) = (position(41), position(42))
        {
            let [from, to] = [start, end].map(|at| self.number(own[at]));
            let (from, to) = (from?, to?);
            let (from, to) = arc_angles(0.0 - to, 0.0 - from, std::f64::consts::TAU);
            out[start] = Out::Set(own[start], number(from));
            out[end] = Out::Set(own[end], number(to));
        }
        Ok(())
    }

    /// The extended data `xdata` mapped by `map`, of the world, into `out`: a world point
    /// (1011) moves, a displacement (1012) turns and scales, a direction (1013) only turns,
    /// and a distance (1041) and a scale factor (1042) scale (review 2026-10-29 CD-70) by
    /// `length_scale`: 1 for a stretch, which reshapes the line and not the drawing
    /// (review 2026-10-31 P3).
    fn map_extended_data(
        &self,
        xdata: &[usize],
        out: &mut [Out],
        map: &Affine,
        length_scale: f64,
    ) -> Result<(), EditedDxfError> {
        let [[a, b, _], [c, d, _]] = *map;
        let scale = (a * d - b * c).abs().sqrt();
        let mut skip = false;
        for (at, &index) in xdata.iter().enumerate() {
            if std::mem::take(&mut skip) {
                continue;
            }
            let code = self.pairs[index].code;
            match code {
                1011..=1013 => {
                    let next = xdata
                        .get(at + 1)
                        .copied()
                        .filter(|next| self.pairs[*next].code == code + 10)
                        .ok_or(DxfEditRefusal::Malformed)?;
                    let point = [self.number(index)?, self.number(next)?];
                    let turned = [a * point[0] + b * point[1], c * point[0] + d * point[1]];
                    let [x, y] = match code {
                        1011 => apply(map, point),
                        1012 if scale > 0.0 => turned.map(|value| value * length_scale / scale),
                        1012 => turned,
                        _ if scale > 0.0 => turned.map(|value| value / scale),
                        _ => point,
                    };
                    out[at] = Out::Set(index, number(x));
                    out[at + 1] = Out::Set(next, number(y));
                    skip = true;
                }
                1041 | 1042 => {
                    out[at] = Out::Set(index, number(self.number(index)? * length_scale));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// The groups of a HATCH or MPOLYGON, `own`, mapped by `map` into `out`, by where they
    /// stand: the boundary paths (polylines with their bulges, or lines, arcs, elliptical
    /// arcs and splines), then the pattern, its lines and the seed points. The elevation
    /// before the paths stays. Mapped, it no longer follows the entities it was made from:
    /// it is written as not associative, without their handles; unless it `follows` them,
    /// moved with it by the same map (review 2026-11-01 CD-105).
    fn map_hatch(
        &self,
        own: &[usize],
        out: &mut [Out],
        map: &Affine,
        HatchMap {
            turn,
            mirrored,
            scale,
            follows,
        }: HatchMap,
    ) -> Result<(), EditedDxfError> {
        let code = |at: usize| self.pairs[own[at]].code;
        let value = |at: usize| self.number(own[at]);
        let integer = |at: usize| self.integer(own[at]);
        let set = |out: &mut [Out], at: usize, value: f64| {
            out[at] = Out::Set(own[at], number(value));
        };
        // The point (or with `linear` the direction) whose X is at `at` and Y at `at + 1`
        // of group `y`.
        let xy = |out: &mut [Out], at: usize, y: i32, linear: bool| {
            if at + 1 >= own.len() || code(at + 1) != y {
                return Err(EditedDxfError::from(DxfEditRefusal::Malformed));
            }
            let point = [value(at)?, value(at + 1)?];
            let [x, y] = if linear {
                let [[a, b, _], [c, d, _]] = *map;
                [a * point[0] + b * point[1], c * point[0] + d * point[1]]
            } else {
                apply(map, point)
            };
            set(out, at, x);
            set(out, at + 1, y);
            Ok(())
        };
        let starts = (0..own.len())
            .filter(|at| code(*at) == 92)
            .collect::<Vec<_>>();
        let first = *starts.first().ok_or(DxfEditRefusal::Malformed)?;
        if !follows && let Some(at) = (0..first).find(|at| code(*at) == 71) {
            set(out, at, 0.0);
        }
        let mut trailing = own.len();
        for (path, &start) in starts.iter().enumerate() {
            let end = starts.get(path + 1).copied().unwrap_or(own.len());
            let sources = (start + 1..end)
                .rev()
                .find(|at| code(*at) == 97)
                .ok_or(DxfEditRefusal::Malformed)?;
            let count = integer(sources)?;
            let source_end = sources + 1 + usize::try_from(count).unwrap_or(usize::MAX);
            if source_end > end || (sources + 1..source_end).any(|at| code(at) != 330) {
                return Err(DxfEditRefusal::Malformed.into());
            }
            if !follows {
                set(out, sources, 0.0);
                out[sources + 1..source_end].fill_with(|| Out::Drop);
            }
            if path + 1 == starts.len() {
                trailing = source_end;
            }
            let body = start + 1..sources;
            if integer(start)? & 2 != 0 {
                for at in body {
                    match code(at) {
                        10 => xy(out, at, 20, false)?,
                        42 if mirrored => set(out, at, 0.0 - value(at)?),
                        _ => {}
                    }
                }
                continue;
            }
            let edges = body
                .clone()
                .filter(|at| code(*at) == 72)
                .chain([sources])
                .collect::<Vec<_>>();
            for edge in edges.windows(2) {
                let edge = edge[0]..edge[1];
                let kind = integer(edge.start)?;
                let find = |wanted: i32| edge.clone().find(|at| code(*at) == wanted);
                for at in edge.clone() {
                    match (kind, code(at)) {
                        (1..=4, 10) | (1 | 4, 11) => xy(out, at, code(at) + 10, false)?,
                        (3, 11) | (4, 12 | 13) => xy(out, at, code(at) + 10, true)?,
                        (2, 40) => set(out, at, value(at)? * scale),
                        _ => {}
                    }
                }
                if matches!(kind, 2 | 3)
                    && let (Some(start), Some(end)) = (find(50), find(51))
                {
                    // Counterclockwise from `from` to `to`; a clockwise edge (73 = 0) gives
                    // the angles of its mirror image.
                    let counterclockwise = find(73).map_or(Ok(1.0), value)? != 0.0;
                    let (from, to) = (value(start)?, value(end)?);
                    let (from, to) = if counterclockwise {
                        (from, to)
                    } else {
                        (0.0 - to, 0.0 - from)
                    };
                    // An arc's angles lie in the plane; an elliptical arc's along its axis.
                    let (from, to) = match (kind, mirrored) {
                        (2, false) => (turn + from, turn + to),
                        (2, true) => (turn - to, turn - from),
                        (_, false) => (from, to),
                        (_, true) => (0.0 - to, 0.0 - from),
                    };
                    let (from, to) = if counterclockwise {
                        (from, to)
                    } else {
                        (0.0 - to, 0.0 - from)
                    };
                    let (from, to) = arc_angles(from, to, 360.0);
                    set(out, start, from);
                    set(out, end, to);
                }
            }
        }
        for at in trailing..own.len() {
            match code(at) {
                52 | 53 => set(out, at, turned(value(at)?, turn, mirrored)),
                41 | 49 => set(out, at, value(at)? * scale),
                43 => xy(out, at, 44, false)?,
                45 => xy(out, at, 46, true)?,
                10 => xy(out, at, 20, false)?,
                11 => xy(out, at, 21, true)?,
                460 => {
                    let turn = turn.to_radians();
                    let angle = value(at)?;
                    set(out, at, if mirrored { turn - angle } else { turn + angle });
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Writes the pairs `record` to `out`; a copy (`Some((own, primary, original))`) takes
    /// the handle `own`, and the primary's handle where it named the original's, and
    /// leaves out the reactors and extension dictionary that are the original's.
    fn write_record(
        &self,
        out: &mut Vec<u8>,
        record: &[Out],
        copy: Option<(Option<u64>, Option<u64>, Option<u64>)>,
    ) {
        let mut in_group = false;
        for pair in record {
            let (index, value) = match pair {
                Out::Raw(index) => (*index, None),
                Out::Set(index, value) => (*index, Some(value.as_bytes())),
                Out::Drop => continue,
                Out::New(code, value) => {
                    out.extend_from_slice(format!("{code:>3}").as_bytes());
                    out.extend_from_slice(self.eol);
                    out.extend_from_slice(value.as_bytes());
                    out.extend_from_slice(self.eol);
                    continue;
                }
            };
            let pair = &self.pairs[index];
            let raw = self.value(index);
            let mut value = value.map(<[u8]>::to_vec);
            if value.is_none() && self.misowned.contains(&index) {
                value.clone_from(&self.owner);
            }
            if let Some((own, primary, original)) = copy {
                if pair.code == 102 {
                    in_group = raw.starts_with(b"{");
                    continue;
                }
                if in_group || pair.code == 360 {
                    continue;
                }
                match pair.code {
                    5 => match own {
                        Some(handle) => value = Some(format!("{handle:X}").into_bytes()),
                        None => continue,
                    },
                    330 if original.is_some() && hex(raw) == original => {
                        if let Some(handle) = primary {
                            value = Some(format!("{handle:X}").into_bytes());
                        }
                    }
                    _ => {}
                }
            }
            match value {
                Some(value) => {
                    out.extend_from_slice(&self.source[pair.start()..pair.value().start]);
                    out.extend_from_slice(&value);
                    out.extend_from_slice(self.eol);
                }
                None => out.extend_from_slice(&self.source[pair.start()..pair.end()]),
            }
        }
    }

    /// How many characters `text` is as [`Self::text`] writes it, as it is read (and
    /// escaped beyond ASCII where the drawing is).
    fn text_characters(&self, text: &str) -> usize {
        let percent = percent_coded(text);
        text.chars()
            .map(|character| match character {
                '%' if percent => 3,
                character if special_code(character).is_some() => 3,
                character if character.is_ascii() || character.is_control() || self.utf8 => 1,
                character
                    if !self.escapes
                        && self
                            .code_page
                            .is_some_and(|page| page.encode(character).is_some()) =>
                {
                    1
                }
                character => "\\U+XXXX".len() * character.len_utf16(),
            })
            .sum()
    }

    /// `text` as the drawing writes an MTEXT's text that reads back as `text`: a backslash
    /// and braces escaped, `^` as its `\U+005E`, a line break `\P`, a tab `^I`, ⌀ ° ±
    /// as [`special_code`]; beyond ASCII UTF-8 from DXF 2007 on, else `\U+XXXX` for each
    /// UTF-16 unit, so that the line limit can cut it into pieces anywhere
    /// ([`line_limit::within_line_limit`]).
    fn mtext(&self, text: &str) -> Vec<u8> {
        let percent = percent_coded(text);
        let mut out = Vec::with_capacity(text.len());
        for character in text.chars() {
            if let Some(code) = special_code(character) {
                out.extend_from_slice(code);
                continue;
            }
            match character {
                '%' if percent => out.extend_from_slice(b"%%%"),
                '\\' => out.extend_from_slice(b"\\\\"),
                '{' => out.extend_from_slice(b"\\{"),
                '}' => out.extend_from_slice(b"\\}"),
                '^' => out.extend_from_slice(b"\\U+005E"),
                '\n' => out.extend_from_slice(b"\\P"),
                '\t' => out.extend_from_slice(b"^I"),
                character if character.is_control() => out.push(b' '),
                character if character.is_ascii() || self.utf8 => {
                    out.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
                }
                character => {
                    for unit in character.encode_utf16(&mut [0; 2]) {
                        out.extend_from_slice(format!("\\U+{unit:04X}").as_bytes());
                    }
                }
            }
        }
        out
    }

    /// `text` as the drawing writes a text: UTF-8 from DXF 2007 on, else what is not
    /// ASCII in the drawing's code page, or where that has no byte for it (review
    /// 2026-11-04 P3: it was always) as `\U+XXXX` for each of its UTF-16 units; a `%%`
    /// that would be read as a special character is kept as written, ⌀ ° ± are written as
    /// [`special_code`], and what would end the line is a space.
    fn text(&self, text: &str) -> Vec<u8> {
        self.encoded(text, percent_coded(text))
    }

    /// A name (of a layer) as the drawing writes it: as [`Self::text`], but a name has no
    /// special characters, so `%%` is written as it is (review 2026-11-01 CD-102).
    fn name(&self, name: &str) -> Vec<u8> {
        self.encoded(name, false)
    }

    fn encoded(&self, text: &str, percent: bool) -> Vec<u8> {
        let mut out = Vec::with_capacity(text.len());
        for character in text.chars() {
            if let Some(code) = special_code(character).filter(|_| percent) {
                out.extend_from_slice(code);
                continue;
            }
            match character {
                '%' if percent => out.extend_from_slice(b"%%%"),
                character if character.is_control() => out.push(b' '),
                character if character.is_ascii() || self.utf8 => {
                    out.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
                }
                character => match self.code_page.and_then(|page| page.encode(character)) {
                    Some(bytes) => out.extend(bytes),
                    // Beyond U+FFFF its two UTF-16 units, as a UTF-16 CAD writes it.
                    None => {
                        for unit in character.encode_utf16(&mut [0; 2]) {
                            out.extend_from_slice(format!("\\U+{unit:04X}").as_bytes());
                        }
                    }
                },
            }
        }
        out
    }
}

/// The special-character code a text writes `character` as: ⌀ `%%c`, ° `%%d`, ± `%%p`.
/// AutoCAD draws them so in a shape (SHX) font, as ISO 3098's `isocp.shx`, where their
/// Unicode character shows `?` (Peťo k44420).
fn special_code(character: char) -> Option<&'static [u8]> {
    match character {
        '\u{2300}' => Some(b"%%c"),
        '°' => Some(b"%%d"),
        '±' => Some(b"%%p"),
        _ => None,
    }
}

/// Whether `text` is written with its `%` as `%%%`: where it has `%%`, or a character
/// written as its [`special_code`], so that a `%` before it is not read with it.
fn percent_coded(text: &str) -> bool {
    text.contains("%%")
        || text
            .chars()
            .any(|character| special_code(character).is_some())
}

/// Byte ranges of the source and what replaces each.
type ObjectEdits = Vec<(Range<usize>, Vec<u8>)>;

/// One pair written of a record: as read, with a new value, new, or left out.
enum Out {
    Raw(usize),
    Set(usize, String),
    New(i32, String),
    Drop,
}

/// A map of an entity, of the drawing's units; `stretch` when it makes a straight line
/// shorter or longer, so that its widths stay as they are. The entity written no longer
/// names the handles `removed`. With `vertices_minus_z` the VERTEX records mapped are of a
/// POLYLINE of extrusion −Z. With `follows` an associative hatch moved by the same map as
/// every boundary it follows still follows them (review 2026-11-01 CD-105). With `corners`
/// an LWPOLYLINE of straight sides gets these vertices, of the drawing's units, the first
/// repeated at the end when it is closed ([`AddedObject::Reshaped`]).
#[derive(Clone, Copy)]
struct Mapping<'r> {
    map: Affine,
    stretch: bool,
    removed: &'r BTreeSet<u64>,
    vertices_minus_z: bool,
    follows: bool,
    corners: Option<&'r [[f64; 2]]>,
}

/// How a hatch's angles, lengths and boundary handles go with its map: turned by `turn`
/// degrees, `mirrored`, lengths times `scale`, and whether it still `follows` its
/// boundaries ([`Mapping::follows`]).
#[derive(Clone, Copy)]
struct HatchMap {
    turn: f64,
    mirrored: bool,
    scale: f64,
    follows: bool,
}

/// The map of a polyline whose corners alone are written anew ([`Mapping::corners`]).
const IDENTITY: Affine = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];

/// The records of the straight lines that are stretched ([`UnderlayEdits::stretched_objects`]).
const STRETCHED_RECORDS: [&str; 5] = ["LINE", "LWPOLYLINE", "POLYLINE", "VERTEX", "SEQEND"];

/// What of a record a map changes, by group code.
struct Rules {
    /// The X groups of points; Y is the group 10 after.
    points: &'static [i32],
    /// The X groups of directions, turned but not moved.
    vectors: &'static [i32],
    /// Lengths, scaled.
    lengths: &'static [i32],
    /// Group 42 is a bulge, negated by a mirror.
    bulge: bool,
    /// Groups 50 and 51 are the angles of an arc.
    arc: bool,
    /// Groups 41 and 42 are the parameters of an ellipse's arc.
    ellipse: bool,
    /// The group of a text's rotation in degrees, kept readable.
    rotation: Option<i32>,
    /// The vector group of a text's direction, which decides over its rotation.
    direction: Option<i32>,
    /// An INSERT: groups 41, 42 and 50 are its scales and rotation.
    insert: bool,
    /// Angles in degrees of directions in the plane, turned and mirrored with it.
    angles: &'static [i32],
    /// A HATCH or MPOLYGON: what its groups are depends on where they stand.
    hatch: bool,
    /// A DIMENSION: group 42 is its measurement, and it draws a block of its own.
    dimension: bool,
}

impl Rules {
    fn of(record: &str) -> Option<Self> {
        let plain = Self {
            points: &[],
            vectors: &[],
            lengths: &[],
            bulge: false,
            arc: false,
            ellipse: false,
            rotation: None,
            direction: None,
            insert: false,
            angles: &[],
            hatch: false,
            dimension: false,
        };
        Some(match record {
            "LINE" => Self {
                points: &[10, 11],
                ..plain
            },
            "POINT" => Self {
                points: &[10],
                ..plain
            },
            "CIRCLE" => Self {
                points: &[10],
                lengths: &[40],
                ..plain
            },
            "ARC" => Self {
                points: &[10],
                lengths: &[40],
                arc: true,
                ..plain
            },
            "LWPOLYLINE" => Self {
                points: &[10],
                lengths: &[40, 41, 43],
                bulge: true,
                ..plain
            },
            "POLYLINE" => Self {
                lengths: &[40, 41],
                ..plain
            },
            "VERTEX" => Self {
                points: &[10],
                lengths: &[40, 41],
                bulge: true,
                ..plain
            },
            "SEQEND" => plain,
            "TEXT" | "ATTRIB" | "ATTDEF" => Self {
                points: &[10, 11],
                lengths: &[40],
                rotation: Some(50),
                ..plain
            },
            "MTEXT" => Self {
                points: &[10],
                vectors: &[11],
                lengths: &[40, 41, 42, 43],
                rotation: Some(50),
                direction: Some(11),
                ..plain
            },
            "INSERT" => Self {
                points: &[10],
                lengths: &[44, 45],
                insert: true,
                ..plain
            },
            "ELLIPSE" => Self {
                points: &[10],
                vectors: &[11],
                ellipse: true,
                ..plain
            },
            "SPLINE" => Self {
                points: &[10, 11],
                vectors: &[12, 13],
                ..plain
            },
            "SOLID" | "TRACE" | "3DFACE" => Self {
                points: &[10, 11, 12, 13],
                ..plain
            },
            "LEADER" => Self {
                points: &[10],
                vectors: &[211, 212, 213],
                lengths: &[40, 41],
                ..plain
            },
            "MESH" => Self {
                points: &[10],
                ..plain
            },
            "HATCH" | "MPOLYGON" => Self {
                hatch: true,
                ..plain
            },
            "DIMENSION" => Self {
                points: &[10, 11, 13, 14, 15, 16],
                vectors: &[12],
                angles: &[50, 53],
                dimension: true,
                ..plain
            },
            _ => return None,
        })
    }
}

/// The direction at `degrees` in the plane, turned by `turn` and mirrored when `mirrored`.
fn turned(degrees: f64, turn: f64, mirrored: bool) -> f64 {
    if mirrored {
        turn - degrees
    } else {
        turn + degrees
    }
    .rem_euclid(360.0)
}

/// The angles `from` to `to` of an arc, in a full turn of `period`, written from within one
/// turn. A whole turn keeps its span, so `0 / 360` moved stays a whole circle and is not
/// written `0 / 0`, which other readers take as nothing (review 2026-11-01 CD-100). It has
/// no start to see, so it is written `0 / period` however it was turned, not `30 / 390`
/// past one turn (review 2026-11-02 CD-100).
fn arc_angles(from: f64, to: f64, period: f64) -> (f64, f64) {
    let span = to - from;
    let turns = (span / period).round();
    if turns != 0.0 && (span - turns * period).abs() <= ketchup_tolerance::ROUNDING * period {
        (0.0, period)
    } else {
        (from.rem_euclid(period), to.rem_euclid(period))
    }
}

/// The next of `handles`, which moves on past it.
fn take_handle(handles: &mut Option<u64>) -> Option<u64> {
    let handle = (*handles)?;
    *handles = handle.checked_add(1);
    Some(handle)
}

fn hex(value: &[u8]) -> Option<u64> {
    u64::from_str_radix(std::str::from_utf8(value).ok()?, 16).ok()
}

/// `value` as a DXF number: the shortest text that reads back as it, without `-0`.
fn number(value: f64) -> String {
    let value = if value == 0.0 { 0.0 } else { value };
    format!("{value}")
}

/// The group pairs of `source`, line by line, in one pass; a byte order mark before them
/// and what may follow the last line ([`super::is_trailing`]) are none.
fn pairs(source: &[u8]) -> Result<Vec<Pair>, EditedDxfError> {
    let first = if source.starts_with(super::BYTE_ORDER_MARK) {
        super::BYTE_ORDER_MARK.len()
    } else {
        0
    };
    let end = source
        .iter()
        .rposition(|byte| !super::is_trailing(*byte))
        .map_or(first, |last| last + 1);
    // Up to the end of its last line, which keeps its line break.
    let end = source[end..]
        .iter()
        .position(|byte| *byte == b'\n')
        .map_or(source.len(), |at| end + at + 1);
    let whole = source;
    let source = &source[..end];
    // A line from `start`: where it starts, where its content ends, and past its end.
    let line = |start: usize| {
        let end = source[start..]
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(source.len(), |at| start + at);
        let content_end = if end > start && source[end - 1] == b'\r' {
            end - 1
        } else {
            end
        };
        (start, content_end, (end + 1).min(source.len()))
    };
    let place = |at: usize| {
        u32::try_from(at)
            .map_err(|_out_of_range: std::num::TryFromIntError| DxfEditRefusal::TooLarge)
    };
    let mut pairs = Vec::new();
    let mut start = first;
    while start < source.len() {
        let (code_start, code_end, next) = line(start);
        if next >= source.len() {
            // A last empty line after the end of file is no pair.
            if source[code_start..code_end].trim_ascii().is_empty() {
                break;
            }
            // A record whose last value is empty, as a style's without a big font (`4`
            // and an empty line): that line was taken for what follows the last line.
            let empty = (whole.get(next..))
                .and_then(|rest| rest.iter().position(|byte| *byte == b'\n'))
                .filter(|&at| whole[next..next + at].trim_ascii().is_empty());
            let Some(at) = empty else {
                return Err(DxfEditRefusal::Malformed.into());
            };
            let code = std::str::from_utf8(source[code_start..code_end].trim_ascii())
                .ok()
                .and_then(|code| code.parse::<i32>().ok())
                .ok_or(DxfEditRefusal::Malformed)?;
            pairs.push(Pair {
                code,
                start: place(code_start)?,
                value: [place(next)?, place(next)?],
                end: place(next + at + 1)?,
            });
            break;
        }
        let (value_start, value_end, after) = line(next);
        let code = std::str::from_utf8(source[code_start..code_end].trim_ascii())
            .ok()
            .and_then(|code| code.parse::<i32>().ok())
            .ok_or(DxfEditRefusal::Malformed)?;
        pairs.push(Pair {
            code,
            start: place(code_start)?,
            value: [place(value_start)?, place(value_end)?],
            end: place(after)?,
        });
        start = after;
    }
    Ok(pairs)
}
