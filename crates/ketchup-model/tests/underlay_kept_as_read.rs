//! An edit of a drawing changes what was edited and nothing beside it (review R1223og §8,
//! step 7): a hatch keeps the pattern, scale and angle the file laid, a dimension the unit,
//! decimals and direction it was drawn with, a trimmed line the style of its layer, and a
//! paste gives what was copied.

use std::collections::BTreeSet;
use std::sync::Arc;

use ketchup_model::document::{CommandBatch, DocumentStore};
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay, write_edited_dxf};
use ketchup_model::persistence;
use ketchup_model::underlay::angular_dimension::{AngularDimension, AngularGrip};
use ketchup_model::underlay::colors::{ObjectColor, plan_underlay_color};
use ketchup_model::underlay::dimension::{
    DimensionGrip, DimensionMark, DimensionStyle, LinearDimension, plan_underlay_dimension_edit,
};
use ketchup_model::underlay::drawn::{AddedObject, DrawnShape};
use ketchup_model::underlay::drawn_style::drawn_style;
use ketchup_model::underlay::edits::{
    ObjectTransform, UnderlayEdits, UnderlayObjectError, plan_underlay_drawing,
    plan_underlay_object_removal, plan_underlay_object_transform,
};
use ketchup_model::underlay::hatch_pattern::standard_patterns;
use ketchup_model::underlay::linetypes::{GivenLinetype, Linetype, plan_underlay_linetype};
use ketchup_model::underlay::matching::plan_underlay_match;
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::paste::{CopiedObjects, plan_underlay_object_paste};
use ketchup_model::underlay::radial_dimension::{RadialDimension, RadialGrip, RadialKind};
use ketchup_model::underlay::rehatch::{hatch_of, is_kept_as_read};
use ketchup_model::underlay::snap::UnderlaySnapIndex;
use ketchup_model::underlay::trim::plan_trim;
use ketchup_model::underlay::{UnderlayId, UnderlayLines, plan_underlay, weights};

const IDENTITY: [[f64; 3]; 2] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];

/// A drawing in the unit `insunits` (group 70) of `blocks` and `entities`.
pub(super) fn drawing(insunits: u32, blocks: &str, entities: &str) -> String {
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n9\n$HANDSEED\n5\n1000\n\
         9\n$INSUNITS\n70\n{insunits}\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    )
}

pub(super) struct Read {
    pub(super) lines: UnderlayLines,
    pub(super) document: DocumentStore,
    pub(super) id: UnderlayId,
}

impl Read {
    pub(super) fn of(source: &str) -> Self {
        let read = read_dxf_underlay(source.as_bytes(), DxfImportOptions::new(None)).unwrap();
        let mut document = DocumentStore::new();
        let (batch, id) = plan_underlay(
            &document.current(),
            "plan",
            &read.layers,
            &[],
            sha256_bytes(&read.lines.encode()),
            read.offset_mm,
            None,
        )
        .unwrap();
        document.apply_batch(&batch).unwrap();
        Self {
            lines: read.lines,
            document,
            id,
        }
    }

    /// The file `source`, which it was read from, written with its edits and read again.
    pub(super) fn written(&self, source: &str) -> Self {
        let options = DxfImportOptions::new(None);
        let written = write_edited_dxf(source.as_bytes(), options, &self.lines, &self.edits());
        Self::of(std::str::from_utf8(&written.unwrap().dxf).unwrap())
    }

    pub(super) fn edits(&self) -> UnderlayEdits {
        (self.document.current().underlay(self.id).unwrap())
            .edits
            .clone()
    }

    /// The lines as drawn now.
    pub(super) fn drawn(&self) -> UnderlayLines {
        let underlay = self.document.current().underlay(self.id).unwrap().clone();
        self.lines.clone().edited(&underlay.edits, &underlay.layers)
    }

    pub(super) fn object(&self, handle: u64) -> u32 {
        let at = (self.lines.objects().objects.iter())
            .position(|object| object.parent.is_none() && object.handle == handle)
            .unwrap();
        u32::try_from(at).unwrap()
    }

    /// Applies what `plan` makes of the document and its lines, one Undo step.
    pub(super) fn edit(
        &mut self,
        plan: impl FnOnce(&Self, &UnderlayLines) -> Result<CommandBatch, UnderlayObjectError>,
    ) {
        let steps = self.document.visible_undo_steps();
        let batch = plan(self, &self.drawn()).unwrap();
        self.document.apply_batch(&batch).unwrap();
        assert_eq!(self.document.visible_undo_steps(), steps + 1);
    }

    /// The points of the lines object `id` draws now, rounded to a micrometre.
    pub(super) fn runs(&self, id: u32) -> Vec<Vec<[f64; 2]>> {
        let lines = self.drawn();
        let runs = ObjectIndex::new(&lines).own_polylines(id);
        runs.into_iter()
            .map(|run| run.iter().map(|at| at.map(rounded)).collect())
            .collect()
    }
}

pub(super) fn rounded(value: f64) -> f64 {
    // `+ 0.0` leaves no negative zero.
    (value * 1e3).round() / 1e3 + 0.0
}

pub(super) fn line(handle: u32, layer: &str, [a, b, c, d]: [f64; 4]) -> String {
    format!(
        "0\nLINE\n5\n{handle:X}\n100\nAcDbEntity\n8\n{layer}\n100\nAcDbLine\n10\n{a}\n20\n{b}\n11\n{c}\n21\n{d}\n"
    )
}

/// A 1000 mm square hatched in `name`, `pattern` its groups from 76 on.
fn hatch(name: &str, pattern: &str) -> String {
    format!(
        "0\nHATCH\n5\n20\n100\nAcDbEntity\n8\nwalls\n100\nAcDbHatch\n10\n0\n20\n0\n30\n0\n2\n{name}\n\
         70\n0\n71\n0\n91\n1\n92\n3\n72\n0\n73\n1\n93\n4\n10\n0\n20\n0\n10\n1000\n20\n0\n\
         10\n1000\n20\n1000\n10\n0\n20\n1000\n97\n0\n75\n0\n{pattern}98\n0\n"
    )
}

/// The dashes of `hatch`, sorted, each from its lower end, to a micrometre.
fn sorted(dashes: Vec<[[f64; 2]; 2]>) -> Vec<[[f64; 2]; 2]> {
    let mut dashes = (dashes.into_iter())
        .map(|dash| {
            let mut ends = dash.map(|at| at.map(rounded));
            ends.sort_by(|a, b| a.partial_cmp(b).unwrap());
            ends
        })
        .collect::<Vec<_>>();
    dashes.sort_by(|a, b| a.partial_cmp(b).unwrap());
    dashes
}

fn dashes_of(read: &Read, id: u32) -> Vec<[[f64; 2]; 2]> {
    let lines = read.drawn();
    let runs = ObjectIndex::new(&lines).own_polylines(id);
    sorted(runs.into_iter().map(|run| [run[0], run[1]]).collect())
}

/// R1223og-AN-1: a hatch named ANSI31 was edited at scale 1 and angle 0 in Kečup's ANSI31,
/// whatever its file laid, and a corner moved redrew it so.
#[test]
fn a_hatch_of_a_known_name_is_edited_as_its_file_laid_it() {
    let known = standard_patterns();
    // ANSI31 at scale 20 and 15° from (7, 3); the drawing's own ANSI31, lines 40 mm apart
    // level and broken; ANSI31 named without its lines; a user pattern named without them.
    let (sin, cos) = 60_f64.to_radians().sin_cos();
    let step = 3.175 * 20.0;
    let laid = format!(
        "76\n1\n52\n15\n41\n20\n77\n0\n78\n1\n53\n60\n43\n7\n44\n3\n45\n{}\n46\n{}\n79\n0\n",
        -sin * step,
        cos * step
    );
    let own = "76\n1\n52\n0\n41\n2\n77\n0\n78\n1\n53\n0\n43\n0\n44\n5\n45\n0\n46\n40\n79\n2\n49\n30\n49\n-10\n";
    for (name, pattern, scale, angle_deg, is_known) in [
        ("ANSI31", laid.as_str(), 20.0, 15.0, true),
        ("ANSI31", own, 2.0, 0.0, false),
        ("ANSI31", "76\n1\n52\n30\n41\n25\n77\n0\n", 25.0, 30.0, true),
        ("_USER", "76\n0\n52\n10\n41\n50\n77\n1\n", 50.0, 10.0, false),
    ] {
        let read = Read::of(&drawing(4, "", &hatch(name, pattern)));
        let id = read.object(0x20);
        let as_read = hatch_of(&read.lines, &read.edits(), id, &known).unwrap();
        assert!((as_read.scale - scale).abs() < 1e-9, "{name}: {as_read:?}");
        assert!((as_read.angle_deg - angle_deg).abs() < 1e-9, "{name}");
        let given = as_read.pattern.clone().unwrap();
        assert_eq!(given.name, name);
        assert_eq!(given == known[0], is_known, "{name} {pattern}");
        let dashes = dashes_of(&read, id);
        assert!(dashes.len() > 10, "{name}: {}", dashes.len());
        assert_eq!(sorted(as_read.dashes().unwrap()), dashes, "{name}");
    }
}

/// R1223og-AN-1: the brush gives the pattern as laid; from a hatch whose pattern has no
/// lines to give it takes nothing, rather than paint the other solid.
#[test]
fn the_brush_gives_a_hatch_as_its_file_laid_it() {
    let known = standard_patterns();
    let second = hatch("SOLID", "76\n1\n")
        .replace("5\n20\n", "5\n21\n")
        .replace("70\n0\n71", "70\n1\n71");
    let first = hatch("ANSI31", "76\n1\n52\n30\n41\n25\n77\n0\n");
    let mut read = Read::of(&drawing(4, "", &(first + &second)));
    let (from, to) = (read.object(0x20), read.object(0x21));
    read.edit(|read, lines| {
        plan_underlay_match(
            &read.document.current(),
            read.id,
            lines,
            from,
            &[to],
            &known,
        )
    });
    let given = hatch_of(&read.drawn(), &read.edits(), to, &known).unwrap();
    assert_eq!(given.pattern.as_ref(), Some(&known[0]));
    assert_eq!((given.scale, given.angle_deg), (25.0, 30.0));
    assert_eq!(dashes_of(&read, to), dashes_of(&read, from));
}

/// R1223og-AN-3: the lines of a hatch are no point of a wall; its outline is.
#[test]
fn a_hatch_gives_no_snap_and_the_lines_around_it_do() {
    let outline = line(0x10, "walls", [0.0, 0.0, 1000.0, 0.0]);
    let read = Read::of(&drawing(
        4,
        "",
        &(outline.clone() + &hatch("ANSI31", "76\n1\n52\n0\n41\n20\n77\n0\n")),
    ));
    let id = read.object(0x20);
    let index = UnderlaySnapIndex::new(&read.lines);
    assert_eq!(index.segment_count(), read.lines.segment_count());
    let all = |_| true;
    for [start, end] in dashes_of(&read, id) {
        for at in [start, end] {
            // On the outline only the nearest point of the outline itself answers.
            let snaps = index.snaps(at, 5.0, all);
            for snap in snaps.iter() {
                let (layer, point) = read.lines.segment_start(snap.segment).unwrap();
                let index = ObjectIndex::new(&read.lines);
                assert_eq!(index.object_drawing(layer, point), Some(read.object(0x10)));
            }
        }
    }
    assert_eq!(
        index
            .snaps([1001.0, 1.0], 5.0, all)
            .endpoint
            .unwrap()
            .point_mm,
        [1000.0, 0.0]
    );
    assert!(index.snaps([500.0, 500.0], 200.0, all).nearest.is_none());

    // Picked by its area, not in a hole of it nor beside it.
    let index = ObjectIndex::new(&read.lines);
    let at = |point| index.object_with_area_at(point, |_| true, |_, _| false);
    assert_eq!(at([501.3, 498.7]), Some(id));
    assert_eq!(at([1001.0, 500.0]), None);
}

/// A linear dimension of `points` (13, 14, 10) with the groups `more`, showing `text`.
fn dimension(points: [[f64; 2]; 3], more: &str, text: &str) -> (String, String) {
    let [[ax, ay], [bx, by], [lx, ly]] = points;
    let block = format!(
        "0\nBLOCK\n8\n0\n2\n*D1\n70\n1\n10\n0\n20\n0\n3\n*D1\n\
         0\nLINE\n8\n0\n10\n{ax}\n20\n{ay}\n11\n{lx}\n21\n{ly}\n\
         0\nTEXT\n8\n0\n10\n{lx}\n20\n{ly}\n40\n2.5\n1\n{text}\n0\nENDBLK\n8\n0\n"
    );
    let entity = format!(
        "0\nDIMENSION\n5\n40\n100\nAcDbEntity\n8\ndims\n100\nAcDbDimension\n2\n*D1\n\
         10\n{lx}\n20\n{ly}\n70\n32\n{more}100\nAcDbAlignedDimension\n\
         13\n{ax}\n23\n{ay}\n14\n{bx}\n24\n{by}\n"
    );
    (block, entity)
}

fn linear(insunits: u32, points: [[f64; 2]; 3], more: &str, text: &str) -> Read {
    let (block, entity) = dimension(points, more, text);
    Read::of(&drawing(insunits, &block, &entity))
}

fn live(read: &Read) -> Option<LinearDimension> {
    read.drawn()
        .linear_dimension(&read.edits(), read.object(0x40))
}

/// R1223og-AN-5: a dimension moved by a grip showed whole millimetres, whatever unit,
/// decimals and sign its drawing wrote.
#[test]
fn a_dimension_moved_by_a_grip_keeps_the_unit_and_decimals_of_its_drawing() {
    // The unit of the drawing, its text of 3500 mm, and what 3520 mm then reads.
    for (insunits, per_mm, shown, longer) in [
        (4, 1.0, "3500", "3520"),
        (4, 1.0, "3500.0", "3520.0"),
        (6, 0.001, "3.50", "3.52"),
        (6, 0.001, "3,500", "3,520"),
        // Zeros left out: written to the millimetre, not rounded to one decimal.
        (6, 0.001, "3,5", "3,52"),
        (5, 0.1, "350", "352"),
        // A detail drawn five times larger (DIMLFAC 0.2).
        (4, 1.0, "700", "704"),
    ] {
        let points = [[0.0, 0.0], [3500.0, 0.0], [3500.0, -500.0]].map(|at| at.map(|v| v * per_mm));
        let more = format!("42\n{}\n", 3500.0 * per_mm);
        let mut read = linear(insunits, points, &more, shown);
        let now = live(&read).unwrap_or_else(|| panic!("{shown} is live"));
        assert_eq!(now.text(), shown);
        let id = read.object(0x40);
        let moved = now.with_grip_at(DimensionGrip::Second, [3520.0, 0.0]);
        assert_eq!(moved.text(), longer);
        read.edit(|read, lines| {
            plan_underlay_dimension_edit(&read.document.current(), read.id, lines, id, moved)
        });
        // Kept through Save, in a format an older Kečup refuses rather than misreads.
        let mut container = persistence::ContainerData::default();
        container.insert_import_blob(read.lines.encode()).unwrap();
        let bytes = persistence::save(&read.document.current());
        let plain = matches!(shown, "3500");
        let format = u16::from_le_bytes([bytes[10], bytes[11]]);
        assert_eq!(format, if plain { 130 } else { 136 }, "{shown}");
        let bytes = persistence::save_container(&read.document.current(), &container).unwrap();
        let reopened = persistence::load(&bytes).unwrap().snapshot();
        assert_eq!(reopened.underlay(read.id).unwrap().edits, read.edits());
    }
}

/// R1223og-AN-5: one whose text no style of Kečup writes stays as read, with no grips.
#[test]
fn a_dimension_kecup_would_write_otherwise_is_not_drawn_anew() {
    let points = [[0.0, 0.0], [3500.0, 0.0], [3500.0, -500.0]];
    for (text, more) in [
        ("3500 mm", ""),
        ("3 500", ""),
        ("3417", ""),
        ("11'-6\"", ""),
        ("~3500", ""),
    ] {
        let read = linear(4, points, &format!("42\n3500\n{more}"), text);
        assert_eq!(live(&read), None, "{text}");
        let id = read.object(0x40);
        let given = LinearDimension::new(points[0], points[1], points[2], 0.0, Default::default());
        assert_eq!(
            plan_underlay_dimension_edit(
                &read.document.current(),
                read.id,
                &read.drawn(),
                id,
                given
            )
            .unwrap_err(),
            UnderlayObjectError::NotADimension(id)
        );
    }
    // A text written around or in place of the value is kept.
    for (text, given) in [
        ("cca 3500 mm", "cca <> mm"),
        ("podľa výrobcu", "podľa výrobcu"),
    ] {
        let read = linear(4, points, &format!("42\n3500\n1\n{given}\n"), text);
        assert_eq!(live(&read).map(|now| now.text()), Some(text.to_owned()));
    }
}

/// Dimensions of a drawing as read, one below another: how long each is, the text it shows,
/// and the one it is given instead of its value.
fn dimensions(insunits: u32, of: &[(f64, &str, &str)]) -> Read {
    let (mut blocks, mut entities) = (String::new(), String::new());
    for (at, (length, shown, given)) in (0_u32..).zip(of) {
        let y = f64::from(at) * 100.0;
        let points = [[0.0, y], [*length, y], [*length, y - 50.0]];
        let more = if given.is_empty() {
            format!("42\n{length}\n")
        } else {
            format!("42\n{length}\n1\n{given}\n")
        };
        let (block, entity) = dimension(points, &more, shown);
        blocks += &block.replace("*D1", &format!("*D{at}"));
        entities += &(entity.replace("*D1", &format!("*D{at}")))
            .replace("5\n40\n", &format!("5\n{:X}\n", 0x40 + at));
    }
    Read::of(&drawing(insunits, &blocks, &entities))
}

/// What the first of `of` reads once its second point is moved to `length_mm`, any text it
/// is given gone.
fn moved_reads(insunits: u32, of: &[(f64, &str, &str)], length_mm: f64) -> String {
    let now = live(&dimensions(insunits, of)).unwrap_or_else(|| panic!("{of:?} is live"));
    let shown = now.with_grip_at(DimensionGrip::Second, [length_mm, now.second_mm[1]]);
    shown.text()
}

/// R1223og-AN-5: where one text does not tell, the drawing's other dimensions do: whether
/// zeros are kept, how many decimals there are and which sign.
#[test]
fn a_dimension_writes_its_number_as_the_rest_of_its_drawing_does() {
    // Two decimals kept: 0,14 is exact, 0,20 beside it says its zeros stay.
    let kept = [(0.14, "0,14", ""), (0.2, "0,20", "")];
    assert_eq!(moved_reads(6, &kept, 200.0), "0,20");
    assert_eq!(moved_reads(6, &kept, 201.5), "0,20");
    // Zeros left out of two decimals: 3,53 beside it is rounded.
    let trimmed = [(3.0, "3", ""), (3.5278, "3,53", "")];
    assert_eq!(moved_reads(6, &trimmed, 3527.8), "3,53");
    assert_eq!(moved_reads(6, &trimmed, 3500.0), "3,5");
    // A number without a decimal sign takes it from the rest.
    assert_eq!(
        moved_reads(6, &[(3.0, "3", ""), (3.52, "3.52", "")], 3020.0),
        "3.02"
    );
    // One rounded to a whole number tells that zeros are left out, not that it has none.
    let whole = [(7.04, "7", ""), (4.4, "4,4", ""), (7.53, "7,5", "")];
    assert_eq!(moved_reads(6, &whole, 5355.0), "5,4");
    let whole = [(2.197, "2,2", ""), (4.731, "4,73", ""), (3.68, "3,68", "")];
    assert_eq!(moved_reads(6, &whole, 5563.0), "5,56");
    // One rounded otherwise than the rest stays so.
    assert_eq!(
        moved_reads(6, &[(3.5278, "3,528", ""), (3.5278, "3,53", "")], 3600.0),
        "3,600"
    );
}

/// R1223og-AN-5: half of the last digit goes up, as CAD programs write it; rounded to even,
/// every other dimension ending in 5 had no grips.
#[test]
fn a_dimension_halfway_between_two_numbers_is_rounded_up() {
    for (insunits, length, shown) in [
        (6, 3.525, "3,53"),
        (6, 0.125, "0,13"),
        (6, 3.505, "3,51"),
        (5, 350.5, "351"),
        (4, 3500.5, "3501"),
        (4, 1234.5, "1235"),
    ] {
        let read = dimensions(insunits, &[(length, shown, "")]);
        assert_eq!(live(&read).map(|now| now.text()).as_deref(), Some(shown));
    }
    let read = dimensions(6, &[(3.525, "3,52", "")]);
    assert_eq!(live(&read), None, "nor is it changed");
}

/// R1223og-AN-5: a number typed over a dimension is no scale of it: 240 with 120 typed over
/// it was measured in halves from then on. The rest of the drawing says how it is written.
#[test]
fn a_text_typed_over_a_dimension_does_not_tell_how_its_value_is_written() {
    for typed in ["120", "480", "VAR", "2x120", "1,2"] {
        assert_eq!(moved_reads(4, &[(240.0, typed, typed)], 161.0), "161");
        let beside = [(240.0, typed, typed), (300.0, "300", "")];
        assert_eq!(moved_reads(4, &beside, 161.0), "161", "{typed}");
    }
    // In a drawing of metres or centimetres what comes back is in them.
    for typed in ["TYP", "3,5 m", "3,55", "7"] {
        let beside = [(3.5, typed, typed), (2.4, "2,40", ""), (3.55, "3,55", "")];
        assert_eq!(moved_reads(6, &beside, 3520.0), "3,52", "{typed}");
        let beside = [(350.0, typed, typed), (315.5, "315.5", "")];
        assert_eq!(moved_reads(5, &beside, 3525.0), "352.5", "{typed}");
    }
    // A program that writes every number as a text given: they are in the drawing's unit.
    let all = [
        (3.5, "3,50", "3,50"),
        (2.4, "2,40", "2,40"),
        (3.0, "TYP", "TYP"),
    ];
    assert_eq!(moved_reads(6, &all, 3520.0), "3,52");
    // A mark that happens to be a number among other ones is none.
    let marks = [(1000.0, "1", "1"), (1200.0, "2", "2"), (900.0, "3", "3")];
    assert_eq!(moved_reads(4, &marks, 1100.0), "1100");
}

/// R1223og-AN-5: the signs of a text given are codes in the file and signs in what is shown.
#[test]
fn a_dimension_given_codes_around_its_value_is_live() {
    for (given, shown, longer) in [
        ("%%c<>", "\u{2300}3500", "\u{2300}3520"),
        ("%%p<>", "±3500", "±3520"),
        ("\\A1;<>", "3500", "3520"),
        ("{\\H0.8x;<>} mm", "3500 mm", "3520 mm"),
    ] {
        let read = dimensions(4, &[(3500.0, shown, given)]);
        let now = live(&read).unwrap_or_else(|| panic!("{given} is live"));
        assert_eq!(now.text(), shown);
        let moved = now.with_grip_at(DimensionGrip::Second, [3520.0, 0.0]);
        assert_eq!(moved.text(), longer);
    }
}

/// R1223og-AN-5: the brush gave a plan's dimension the scale of a detail's, 240 became 48.
#[test]
fn the_brush_does_not_change_the_number_of_a_dimension() {
    let mut read = dimensions(4, &[(200.0, "40", ""), (240.0, "240", "")]);
    let [from, to] = [0x40, 0x41].map(|handle| read.object(handle));
    let arrows = LinearDimension {
        style: DimensionStyle {
            mark: DimensionMark::Arrow,
            ..live(&read).unwrap().style
        },
        ..live(&read).unwrap()
    };
    read.edit(|read, lines| {
        plan_underlay_dimension_edit(&read.document.current(), read.id, lines, from, arrows)
    });
    read.edit(|read, lines| {
        let current = read.document.current();
        plan_underlay_match(&current, read.id, lines, from, &[to], &standard_patterns())
    });
    let now = (read.drawn().linear_dimension(&read.edits(), to)).unwrap();
    assert_eq!(now.style.mark, DimensionMark::Arrow, "it takes the look");
    assert_eq!(now.text(), "240");
}

/// R1223og-AN-5: a dimension enlarged with its drawing still shows the number it was read
/// with, and one made longer measures as it now lies.
#[test]
fn a_dimension_enlarged_in_kecup_stays_live() {
    let mut read = dimensions(6, &[(3.5, "3,50", "")]);
    let id = read.object(0x40);
    let twice = [[2.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
    read.edit(|read, lines| {
        let current = read.document.current();
        plan_underlay_object_transform(
            &current,
            read.id,
            lines,
            &[id],
            &twice,
            ObjectTransform::Move { known: &[] },
        )
    });
    assert_eq!(live(&read).unwrap().text(), "7,00");
}

/// Angles of 45° and, below it, another whose arm goes to `at`, each showing the text given
/// first and given the one second (its group 1).
fn angles(of: &[([f64; 2], &str, &str)]) -> Read {
    let (mut blocks, mut entities) = (String::new(), String::new());
    for (at, ([x, y], shown, given)) in (0_u32..).zip(of) {
        blocks += &format!(
            "0\nBLOCK\n8\n0\n2\n*D{at}\n70\n1\n10\n0\n20\n0\n3\n*D{at}\n\
             0\nTEXT\n8\n0\n10\n80\n20\n30\n40\n2.5\n1\n{shown}\n0\nENDBLK\n8\n0\n"
        );
        entities += &format!(
            "0\nDIMENSION\n5\n{:X}\n100\nAcDbEntity\n8\ndims\n100\nAcDbDimension\n2\n*D{at}\n\
             10\n90\n20\n40\n11\n80\n21\n30\n70\n37\n{given}\
             13\n100\n23\n0\n14\n{x}\n24\n{y}\n15\n0\n25\n0\n",
            0x40 + at
        );
    }
    Read::of(&drawing(4, &blocks, &entities))
}

fn angle(read: &Read) -> Option<AngularDimension> {
    (read.lines).angular_dimension(&read.edits(), read.object(0x40))
}

/// R1223og-AN-5: an angle in minutes is none Kečup writes; in degrees it keeps its decimals.
#[test]
fn an_angle_kecup_would_write_otherwise_is_not_drawn_anew() {
    for (shown, is_live) in [
        ("45°", true),
        ("45.0°", true),
        ("45°0'", false),
        ("50g", false),
    ] {
        let read = angles(&[([100.0, 100.0], shown, "")]);
        assert_eq!(
            angle(&read).map(|angle| angle.text()),
            is_live.then(|| shown.to_owned())
        );
    }
}

/// R1223og-AN-5: the drawing's other angles tell the decimals of one that shows none.
#[test]
fn an_angle_writes_its_number_as_the_rest_of_its_drawing_does() {
    let read = angles(&[([100.0, 100.0], "45°", ""), ([80.0, 60.0], "36,87°", "")]);
    let now = angle(&read).unwrap();
    assert_eq!(now.text(), "45°");
    let moved = now.with_grip_at(AngularGrip::Second, [100.0, 80.0]);
    assert_eq!(moved.text(), "38,66°");
    let back = moved.with_grip_at(AngularGrip::Second, [100.0, 100.0]);
    assert_eq!(back.text(), "45°");
}

/// A number typed over a radius or an angle stayed when a grip changed what it measures.
#[test]
fn a_text_typed_over_a_radius_or_an_angle_goes_once_it_is_untrue() {
    let read = angles(&[([100.0, 100.0], "50°", "1\n50%%d\n")]);
    let now = angle(&read).unwrap();
    let wider = now.with_grip_at(AngularGrip::Arc, [120.0, 50.0]);
    assert_eq!(wider.text(), "50°", "it still measures the same");
    let moved = now.with_grip_at(AngularGrip::Second, [0.0, 100.0]);
    assert_eq!(moved.text(), "90°");

    let radius = RadialDimension {
        kind: RadialKind::Radius,
        center_mm: [0.0, 0.0],
        chord_mm: [50.0, 0.0],
        text_beyond_mm: 10.0,
        text_override: "R25".to_owned(),
        style: DimensionStyle::default(),
    };
    let turned = radius.with_grip_at(RadialGrip::Text, [0.0, 70.0]);
    assert_eq!(turned.text(), "R25");
    let larger = radius.with_grip_at(RadialGrip::Chord, [80.0, 0.0]);
    assert_eq!(larger.text(), "R80");
}

/// R1223og-AN-5: a dimension that shows no text, once it shows one, is in the drawing's unit.
#[test]
fn a_dimension_without_a_text_is_written_as_the_rest_of_its_drawing() {
    let of = [(0.2, "HIDDEN", ""), (0.14, "0,14", ""), (0.1, "0,10", "")];
    let (mut blocks, mut entities) = (String::new(), String::new());
    for (at, (length, shown, _)) in (0_u32..).zip(of) {
        let y = f64::from(at) * 100.0;
        let points = [[0.0, y], [length, y], [length, y - 50.0]];
        let (block, entity) = dimension(points, &format!("42\n{length}\n"), shown);
        blocks += &(block.replace("*D1", &format!("*D{at}"))).replace("\nHIDDEN\n", "\n \n");
        entities += &(entity.replace("*D1", &format!("*D{at}")))
            .replace("5\n40\n", &format!("5\n{:X}\n", 0x40 + at));
    }
    let hidden = Read::of(&drawing(6, &blocks, &entities));
    let text = blocks.find("0\nTEXT\n").unwrap();
    let end = text + blocks[text..].find("0\nENDBLK\n").unwrap();
    blocks.replace_range(text..end, "");
    for read in [hidden, Read::of(&drawing(6, &blocks, &entities))] {
        let now = live(&read).unwrap();
        let moved = now.with_grip_at(DimensionGrip::Second, [161.0, now.second_mm[1]]);
        assert_eq!(moved.text(), "0,16");
    }
}

/// R1223og-AN-2: point 10 may be any point of the dimension line; its direction is group 50.
#[test]
fn a_rotated_dimension_runs_the_way_its_drawing_says() {
    // Level from (0, 0) to (3000, 800), its line at y = -500 named by its middle, by its
    // end, and by a point beside the second point measured, which lies on the line.
    for (points, angle, text, value) in [
        (
            [[0.0, 0.0], [3000.0, 800.0], [1500.0, -500.0]],
            0,
            "3000",
            3000.0,
        ),
        (
            [[0.0, 0.0], [3000.0, 800.0], [3000.0, -500.0]],
            0,
            "3000",
            3000.0,
        ),
        (
            [[0.0, 0.0], [3000.0, 800.0], [1000.0, 800.0]],
            0,
            "3000",
            3000.0,
        ),
        (
            [[0.0, 0.0], [3000.0, 800.0], [-400.0, 123.0]],
            90,
            "800",
            800.0,
        ),
        (
            [[0.0, 0.0], [3000.0, 4000.0], [100.0, 900.0]],
            30,
            "4598",
            4598.076,
        ),
    ] {
        let more = format!("42\n{value}\n");
        let (block, entity) = dimension(points, &more, text);
        let entity = format!("{entity}50\n{angle}\n100\nAcDbRotatedDimension\n");
        let read = Read::of(&drawing(4, &block, &entity));
        let now = live(&read).unwrap_or_else(|| panic!("{points:?} at {angle}"));
        assert!((now.angle_deg - f64::from(angle)).abs() < 1e-6, "{now:?}");
        assert!((now.measurement() - value).abs() < 1e-3);
        assert_eq!(now.text(), text);
        // The line runs where the drawing has it.
        let (sin, cos) = f64::from(angle).to_radians().sin_cos();
        let off = |at: [f64; 2]| at[1] * cos - at[0] * sin;
        assert!((off(now.ends()[0]) - off(points[2])).abs() < 1e-6);
    }
}

/// R1223og-AN-2: a rotated dimension that does not name its direction runs along X, also
/// with a text given; one that would measure otherwise than its drawing says stays as read.
#[test]
fn a_rotated_dimension_without_a_direction_is_level() {
    let points = [[0.0, 0.0], [3000.0, 800.0], [1500.0, -500.0]];
    for (text, given) in [("3000", ""), ("EQ", "1\nEQ\n")] {
        let read = linear(4, points, &format!("42\n3000\n{given}"), text);
        let now = live(&read).unwrap_or_else(|| panic!("{text}"));
        assert!(
            (now.angle_deg, now.measurement()) == (0.0, 3000.0),
            "{now:?}"
        );
    }
    let read = linear(4, points, "42\n2500\n1\nEQ\n", "EQ");
    assert_eq!(live(&read), None);
    // One measured upright or aslant stays on the line it is drawn on.
    let upright = [[0.0, 0.0], [0.0, 2000.0], [600.0, 2000.0]];
    let now = live(&linear(4, upright, "42\n2000\n", "2000")).unwrap();
    assert_eq!(now.grip(DimensionGrip::FirstEnd).map(rounded), [600.0, 0.0]);
    let aslant = [[0.0, 0.0], [300.0, 400.0], [260.0, 430.0]];
    let now = live(&linear(4, aslant, "42\n500\n", "500")).unwrap();
    assert_eq!(
        now.grip(DimensionGrip::FirstEnd).map(rounded),
        [-40.0, 30.0]
    );
}

/// R1223og-AN-5: a radius of a drawing in metres moved by its text stays in metres.
#[test]
fn a_radius_of_a_drawing_in_metres_stays_in_metres() {
    let block = "0\nBLOCK\n8\n0\n2\n*D1\n70\n1\n10\n0\n20\n0\n3\n*D1\n\
         0\nTEXT\n8\n0\n10\n0\n20\n0.7\n40\n0.125\n1\nR0,50\n0\nENDBLK\n8\n0\n";
    let entity = "0\nDIMENSION\n5\n40\n100\nAcDbEntity\n8\ndims\n100\nAcDbDimension\n2\n*D1\n\
         10\n0\n20\n0\n11\n0\n21\n0.7\n70\n36\n42\n0.5\n15\n0\n25\n0.5\n";
    let read = Read::of(&drawing(6, block, entity));
    let edits = read.edits();
    let radius = (read.lines.radial_dimension(&edits, read.object(0x40))).expect("a radius");
    assert_eq!(radius.text(), "R0,50");
    let moved = radius.with_grip_at(RadialGrip::Text, [0.0, 900.0]);
    assert_eq!(moved.text(), "R0,50");
}

/// R1223og-UL-5: the pieces of a line drawn in Kečup were given color 7 and weight 0.
#[test]
fn a_trimmed_line_drawn_in_kecup_keeps_the_style_of_its_layer() {
    let mut read = Read::of(&drawing(
        4,
        "",
        &(line(0x10, "walls", [400.0, -100.0, 400.0, 100.0])
            + &line(0x11, "walls", [600.0, -100.0, 600.0, 100.0])),
    ));
    let long = DrawnShape::Polyline {
        points_mm: vec![[0.0, 0.0], [1000.0, 0.0]],
        closed: false,
    };
    read.edit(|read, _| {
        plan_underlay_drawing(&read.document.current(), read.id, "walls", vec![long])
    });
    let lines = read.drawn();
    let added = u32::try_from(lines.objects().objects.len() - 1).unwrap();
    let style = drawn_style(
        &lines,
        &read.edits(),
        &ObjectIndex::new(&lines),
        added,
        std::iter::empty(),
    )
    .unwrap();
    assert_eq!(
        (style.color, style.weight),
        (ObjectColor::ByLayer, weights::BY_LAYER)
    );
    let trim = |read: &mut Read, object: u32, at: [f64; 2]| {
        read.edit(|read, lines| {
            let current = read.document.current();
            Ok(plan_trim(&current, read.id, lines, object, at, &BTreeSet::new()).unwrap())
        });
    };
    trim(&mut read, added, [500.0, 0.0]);
    let edits = read.edits();
    assert_eq!(read.runs(added + 1), [[[0.0, 0.0], [400.0, 0.0]]]);
    assert_eq!(read.runs(added + 2), [[[600.0, 0.0], [1000.0, 0.0]]]);
    assert!(edits.colored_objects.is_empty(), "{edits:?}");
    assert!(edits.weighted_objects.is_empty(), "{edits:?}");
    assert!(edits.linetyped_objects.is_empty(), "{edits:?}");

    // One given a color keeps it on both pieces.
    read.document.undo();
    let red = ObjectColor::Index(1);
    read.edit(|read, lines| {
        plan_underlay_color(&read.document.current(), read.id, lines, &[added], red)
    });
    trim(&mut read, added, [500.0, 0.0]);
    let edits = read.edits();
    for piece in [added + 1, added + 2] {
        assert_eq!(edits.colored_objects.get(&piece), Some(&red));
        assert!(!edits.weighted_objects.contains_key(&piece));
    }
}

/// R1223og-UL-2: once the drawing changed at all, a paste gave what an object of the same
/// number had become, or shapes without their style.
#[test]
fn a_paste_gives_what_was_copied_whatever_became_of_it() {
    let mut read = Read::of(&drawing(
        4,
        "",
        &(line(0x10, "walls", [0.0, 0.0, 1000.0, 0.0])
            + &line(0x11, "axes", [0.0, 500.0, 9.0, 500.0])),
    ));
    let wall = read.object(0x10);
    let red = ObjectColor::Index(1);
    read.edit(|read, lines| {
        plan_underlay_color(&read.document.current(), read.id, lines, &[wall], red)
    });
    let copied = CopiedObjects {
        underlay: read.document.current().underlay(read.id).unwrap().clone(),
        lines: Arc::new(read.drawn()),
        objects: BTreeSet::from([wall]),
    };
    // Moved, given another color, then taken out.
    let by = |x: f64, y: f64| [[1.0, 0.0, x], [0.0, 1.0, y]];
    read.edit(|read, lines| {
        let current = read.document.current();
        plan_underlay_object_transform(
            &current,
            read.id,
            lines,
            &[wall],
            &by(0.0, 77.0),
            ObjectTransform::Move { known: &[] },
        )
    });
    read.edit(|read, lines| {
        plan_underlay_color(
            &read.document.current(),
            read.id,
            lines,
            &[wall],
            ObjectColor::Index(3),
        )
    });
    read.edit(|read, lines| {
        plan_underlay_object_removal(&read.document.current(), read.id, lines, &[wall])
    });
    for (paste, x) in [2000.0, 4000.0].into_iter().enumerate() {
        read.edit(|read, lines| {
            let current = read.document.current();
            plan_underlay_object_paste(&current, read.id, &read.lines, lines, &copied, &by(x, 0.0))
        });
        let added = u32::try_from(2 + paste).unwrap();
        assert_eq!(read.runs(added), [[[x, 0.0], [x + 1000.0, 0.0]]]);
        assert_eq!(read.edits().colored_objects.get(&added), Some(&red));
        let lines = read.drawn();
        let object = &lines.objects().objects[usize::try_from(added).unwrap()];
        assert_eq!(lines.objects().layer_name(object), "walls");
    }
    assert!(read.runs(wall).is_empty(), "the one taken out stays out");
    // Written back as copies of its own entity.
    let source = drawing(
        4,
        "",
        &(line(0x10, "walls", [0.0, 0.0, 1000.0, 0.0])
            + &line(0x11, "axes", [0.0, 500.0, 9.0, 500.0])),
    );
    let written = write_edited_dxf(
        source.as_bytes(),
        DxfImportOptions::new(None),
        &read.lines,
        &read.edits(),
    )
    .unwrap()
    .dxf;
    let again = read_dxf_underlay(&written, DxfImportOptions::new(None)).unwrap();
    assert_eq!(again.lines.objects().objects.len(), 3);

    // Objects of another drawing are not its own.
    let other = CopiedObjects {
        underlay: {
            let mut other = copied.underlay.clone();
            other.lines_sha256 = [7; 32];
            other
        },
        ..copied
    };
    let refused = plan_underlay_object_paste(
        &read.document.current(),
        read.id,
        &read.lines,
        &read.drawn(),
        &other,
        &IDENTITY,
    );
    assert!(matches!(refused, Err(UnderlayObjectError::Plan(_))));
}

/// R1223og-UL-2: what was drawn on a layer made for it, undone since, pastes on that layer.
#[test]
fn a_paste_brings_back_the_layer_of_what_was_copied() {
    let mut read = Read::of(&drawing(4, "", &line(0x10, "walls", [0.0, 0.0, 9.0, 0.0])));
    let shape = DrawnShape::Circle {
        center_mm: [100.0, 100.0],
        radius_mm: 50.0,
    };
    read.edit(|read, _| {
        plan_underlay_drawing(&read.document.current(), read.id, "0", vec![shape.clone()])
    });
    let copied = CopiedObjects {
        underlay: read.document.current().underlay(read.id).unwrap().clone(),
        lines: Arc::new(read.drawn()),
        objects: BTreeSet::from([1]),
    };
    read.document.undo();
    let layers = |read: &Read| {
        (read
            .document
            .current()
            .underlay(read.id)
            .unwrap()
            .layers
            .iter())
        .map(|layer| layer.name.clone())
        .collect::<Vec<_>>()
    };
    assert_eq!(layers(&read), ["walls"]);
    read.edit(|read, lines| {
        let current = read.document.current();
        plan_underlay_object_paste(&current, read.id, &read.lines, lines, &copied, &IDENTITY)
    });
    assert_eq!(layers(&read), ["walls", "0"]);
    assert_eq!(
        read.edits().added,
        [AddedObject::Drawn {
            layer: "0".to_owned(),
            shape
        }]
    );
}

/// R1223og-AN-5: a text with the signs an MTEXT gives a meaning is read back as it was given.
#[test]
fn a_dimension_given_a_backslash_or_braces_is_live_after_its_file_is_read_again() {
    let points = [[0.0, 0.0], [3500.0, 0.0], [3500.0, -500.0]];
    let (block, entity) = dimension(points, "42\n3500\n", "3500");
    let source = drawing(4, &block, &entity);
    for given in ["A\\B", "{x}", "<>+0,5\\-0,5"] {
        let mut read = Read::of(&source);
        let now = LinearDimension {
            text_override: given.to_owned(),
            ..live(&read).unwrap()
        };
        let text = now.text();
        read.edit(|read, lines| {
            let id = read.object(0x40);
            plan_underlay_dimension_edit(&read.document.current(), read.id, lines, id, now)
        });
        let again = live(&read.written(&source)).unwrap_or_else(|| panic!("{given} is live"));
        assert_eq!(again.text(), text);
    }
}

/// R1223og-UL-2: a dimension moved by a grip is one object, whatever its block had placed;
/// counted with them, what was copied beside it gave its color to an object drawn later.
#[test]
fn what_is_copied_beside_a_moved_dimension_keeps_its_own_color() {
    let points = [[0.0, 0.0], [3500.0, 0.0], [3500.0, -500.0]];
    let (block, entity) = dimension(points, "42\n3500\n", "3500");
    let wall = line(0x50, "walls", [0.0, 0.0, 3500.0, 0.0]);
    let source = drawing(4, &block, &(entity + &wall));
    let mut read = Read::of(&source);
    let [measured, wall] = [0x40, 0x50].map(|handle| read.object(handle));
    let longer = (live(&read).unwrap()).with_grip_at(DimensionGrip::Second, [3520.0, 0.0]);
    read.edit(|read, lines| {
        plan_underlay_dimension_edit(&read.document.current(), read.id, lines, measured, longer)
    });
    let red = ObjectColor::Index(1);
    read.edit(|read, lines| {
        plan_underlay_color(&read.document.current(), read.id, lines, &[wall], red)
    });
    let up = [[1.0, 0.0, 0.0], [0.0, 1.0, 5000.0]];
    let next = u32::try_from(read.drawn().objects().objects.len()).unwrap();
    read.edit(|read, lines| {
        let current = read.document.current();
        let both = [measured, wall];
        plan_underlay_object_transform(
            &current,
            read.id,
            lines,
            &both,
            &up,
            ObjectTransform::Copy { read: &read.lines },
        )
    });
    let drawn = read.drawn();
    assert_eq!(
        drawn.objects().objects.len(),
        2 + usize::try_from(next).unwrap()
    );
    assert_eq!(read.runs(next + 1), [[[0.0, 5000.0], [3500.0, 5000.0]]]);
    let edits = read.edits();
    assert_eq!(edits.colored_objects.get(&(next + 1)), Some(&red));
    assert_eq!(
        edits.colored_objects.len(),
        2,
        "{:?}",
        edits.colored_objects
    );
    // The file gives them to the same objects.
    let level = |read: &Read| {
        let objects = &read.lines.objects().objects;
        (0..u32::try_from(objects.len()).unwrap())
            .find(|id| read.runs(*id) == [[[0.0, 5000.0], [3500.0, 5000.0]]])
    };
    let file = read.written(&source);
    let index = ObjectIndex::new(&file.lines);
    let wall = level(&file).expect("the copied wall");
    let style = drawn_style(&file.lines, &file.edits(), &index, wall, std::iter::empty());
    assert_eq!(style.map(|style| style.color), Some(red));
    read.edit(|read, lines| {
        let current = read.document.current();
        plan_underlay_object_removal(&current, read.id, lines, &[next + 1])
    });
    assert_eq!(level(&read.written(&source)), None);
}

/// R1223og-UL-2: a linetype undone since comes back with the line; one defined otherwise
/// since is refused by that reason.
#[test]
fn a_paste_brings_back_the_linetype_of_what_was_copied() {
    let mut read = Read::of(&drawing(
        4,
        "",
        &(line(0x10, "walls", [0.0, 0.0, 900.0, 0.0])
            + &line(0x11, "walls", [0.0, 9.0, 900.0, 9.0])),
    ));
    let dashed = |dash: f64| GivenLinetype {
        name: Some("MINE".to_owned()),
        definition: Some(Linetype {
            description: String::new(),
            pattern: vec![dash, -5.0],
        }),
        scale: Some(1.0),
    };
    let give = |read: &mut Read, object: u32, dash: f64| {
        read.edit(|read, lines| {
            let current = read.document.current();
            plan_underlay_linetype(&current, read.id, lines, &[object], &dashed(dash))
        });
    };
    give(&mut read, 0, 10.0);
    let copied = CopiedObjects {
        underlay: read.document.current().underlay(read.id).unwrap().clone(),
        lines: Arc::new(read.drawn()),
        objects: BTreeSet::from([0]),
    };
    read.document.undo();
    assert!(read.edits().linetypes.is_empty());
    let paste = |read: &Read| {
        let current = read.document.current();
        let lines = read.drawn();
        plan_underlay_object_paste(&current, read.id, &read.lines, &lines, &copied, &IDENTITY)
    };
    read.edit(|read, _| paste(read));
    assert_eq!(read.edits().linetypes["MINE"].pattern, [10.0, -5.0]);
    read.document.undo();
    give(&mut read, 1, 20.0);
    assert_eq!(
        paste(&read).unwrap_err(),
        UnderlayObjectError::LinetypeDefinedOtherwise("MINE".to_owned())
    );
    // Given another linetype, as the refusal says, the line no longer stands in the way.
    read.edit(|read, lines| {
        let current = read.document.current();
        plan_underlay_linetype(&current, read.id, lines, &[1], &continuous())
    });
    read.edit(|read, _| paste(read));
    assert_eq!(read.edits().linetypes["MINE"].pattern, [10.0, -5.0]);
}

fn continuous() -> GivenLinetype {
    GivenLinetype {
        name: Some("CONTINUOUS".to_owned()),
        definition: None,
        scale: None,
    }
}

/// R1223og-UL-5: a circle read in a linetype of its file that another was given in another
/// pattern is trimmed once nothing is drawn in that one.
#[test]
fn trim_gives_the_pieces_the_linetype_of_the_file_once_the_name_is_free() {
    let circle = "0\nCIRCLE\n5\n10\n100\nAcDbEntity\n8\nwalls\n6\nMINE\n100\nAcDbCircle\n\
         10\n500\n20\n0\n40\n100\n";
    let walls = circle.to_owned()
        + &line(0x11, "walls", [0.0, 900.0, 900.0, 900.0])
        + &line(0x12, "walls", [500.0, -200.0, 500.0, 200.0]);
    let file = drawing(4, "", &walls).replacen(
        "0\nSECTION\n2\nBLOCKS\n",
        "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n0\nLTYPE\n2\nMINE\n73\n2\n49\n4\n49\n-2\n\
         0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n",
        1,
    );
    let mut read = Read::of(&file);
    let other = GivenLinetype {
        name: Some("MINE".to_owned()),
        definition: Some(Linetype {
            description: String::new(),
            pattern: vec![12.0, -6.0],
        }),
        scale: None,
    };
    let trim = |read: &Read, lines: &UnderlayLines| {
        let current = read.document.current();
        plan_trim(&current, read.id, lines, 0, [600.0, 0.0], &BTreeSet::new())
    };
    for given in [other, continuous()] {
        read.edit(|read, lines| {
            let current = read.document.current();
            plan_underlay_linetype(&current, read.id, lines, &[1], &given)
        });
        let drawn = read.drawn();
        assert_eq!(
            trim(&read, &drawn).is_ok(),
            given.name.as_deref() != Some("MINE")
        );
    }
    read.edit(|read, lines| Ok(trim(read, lines).unwrap()));
    assert_eq!(read.edits().linetypes["MINE"].pattern, [4.0, -2.0]);
}

/// A column hatched under the sparser hatch of the floor shows through it, and is picked.
#[test]
fn the_smallest_hatch_holding_a_point_is_picked() {
    let floor = hatch("ANSI31", "76\n1\n52\n0\n41\n50\n77\n0\n");
    let column = |name: &str, more: &str| {
        (hatch(name, more).replace("5\n20\n", "5\n21\n")).replace("1000", "400")
    };
    for column in [
        column("ANSI37", "76\n1\n52\n0\n41\n10\n77\n0\n"),
        column("SOLID", "76\n1\n").replace("70\n0\n71", "70\n1\n71"),
    ] {
        for entities in [column.clone() + &floor, floor.clone() + &column] {
            let read = Read::of(&drawing(4, "", &entities));
            let index = ObjectIndex::new(&read.lines);
            let at = |point| index.object_with_area_at(point, |_| true, |_, _| false);
            assert_eq!(at([200.0, 200.0]), Some(read.object(0x21)));
            assert_eq!(at([700.0, 700.0]), Some(read.object(0x20)));
        }
    }
    // Under a painted floor nothing painted shows.
    let floor = (hatch("SOLID", "76\n1\n")).replace("70\n0\n71", "70\n1\n71");
    let column = floor.replace("5\n20\n", "5\n21\n").replace("1000", "400");
    let read = Read::of(&drawing(4, "", &(column + &floor)));
    let index = ObjectIndex::new(&read.lines);
    let at = index.object_with_area_at([200.0, 200.0], |_| true, |_, _| false);
    assert_eq!(at, Some(read.object(0x20)));
}

/// R1223og-UL-1: an edge ending on the line but for the rounding of its file still cuts it.
#[test]
fn trim_cuts_at_an_edge_ending_on_the_line_within_rounding() {
    let edge = "0\nLINE\n5\n11\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n10\n2000\n20\n0.000001\n11\n2000\n21\n4000\n";
    let mut read = Read::of(&drawing(
        4,
        "",
        &(line(0x10, "walls", [0.0, 0.0, 4000.0, 0.0]) + edge),
    ));
    read.edit(|read, lines| {
        let current = read.document.current();
        Ok(plan_trim(&current, read.id, lines, 0, [3000.0, 0.0], &BTreeSet::new()).unwrap())
    });
    assert_eq!(read.runs(0), [[[0.0, 0.0], [2000.0, 0.0]]]);
}

/// A pattern of more families of lines than Kečup keeps, by the name of one it knows, is not
/// taken for that one: the hatch stays as read.
#[test]
fn a_hatch_whose_pattern_is_not_kept_is_not_given_another() {
    let families = (0..300_u32)
        .map(|at| format!("53\n0\n43\n0\n44\n{at}\n45\n0\n46\n500\n79\n0\n"))
        .collect::<String>();
    let pattern = format!("76\n1\n52\n0\n41\n1\n77\n0\n78\n300\n{families}");
    let read = Read::of(&drawing(4, "", &hatch("ANSI31", &pattern)));
    let id = read.object(0x20);
    assert!(dashes_of(&read, id).len() > 300);
    let hatch = hatch_of(&read.lines, &read.edits(), id, &standard_patterns()).unwrap();
    assert_eq!(hatch.pattern, None);
    let object = &read.lines.objects().objects[usize::try_from(id).unwrap()];
    assert!(is_kept_as_read(object, &hatch));
    // Nor does the brush paint another hatch solid for it.
    let two = hatch_of_two(&pattern);
    let refused = plan_underlay_match(
        &two.document.current(),
        two.id,
        &two.lines,
        two.object(0x20),
        &[two.object(0x21)],
        &standard_patterns(),
    );
    if let Ok(batch) = refused {
        let mut two = two;
        two.document.apply_batch(&batch).unwrap();
        assert!(two.edits().rehatched_objects.is_empty());
    }
}

/// The square hatched in `pattern` and beside it, handle 21, one in ANSI31.
fn hatch_of_two(pattern: &str) -> Read {
    let known = hatch("ANSI31", "76\n1\n52\n30\n41\n25\n77\n0\n");
    let entities = hatch("ANSI31", pattern) + &known.replace("5\n20\n", "5\n21\n");
    Read::of(&drawing(4, "", &entities))
}

/// R1223og-UL-1: the red preview of Trim read every line of the layer again for each line
/// of the drawing, on every move of the pointer.
#[test]
#[ignore = "perf: release timing budget, runs nightly"]
fn perf_trim_preview_of_a_large_drawing() {
    use ketchup_model::underlay::trim::trim_span;
    let entities = (0..40_000_u32)
        .map(|at| {
            let y = f64::from(at) * 10.0;
            line(0x100 + at, "walls", [0.0, y, 1000.0, y])
        })
        .chain([line(0x10, "walls", [500.0, -5.0, 500.0, 500_000.0])])
        .collect::<String>();
    let read = Read::of(&drawing(4, "", &entities));
    let current = read.document.current();
    let underlay = current.underlay(read.id).unwrap();
    let index = ObjectIndex::new(&read.lines);
    let object = read.object(0x10);
    let begin = std::time::Instant::now();
    let trim = trim_span(
        &current,
        underlay,
        &read.lines,
        &index,
        object,
        [500.0, 2005.0],
        &BTreeSet::new(),
    )
    .unwrap();
    let took = begin.elapsed();
    let removed = trim.removed.iter().map(|at| at.map(rounded));
    assert_eq!(
        removed.collect::<Vec<_>>(),
        [[500.0, 2000.0], [500.0, 2010.0]]
    );
    eprintln!("trim preview: {took:?}");
    assert!(took.as_millis() < 250, "{took:?}");
}
