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
use ketchup_model::underlay::colors::{ObjectColor, plan_underlay_color};
use ketchup_model::underlay::dimension::{
    DimensionGrip, LinearDimension, plan_underlay_dimension_edit,
};
use ketchup_model::underlay::drawn::{AddedObject, DrawnShape};
use ketchup_model::underlay::drawn_style::drawn_style;
use ketchup_model::underlay::edits::{
    UnderlayEdits, UnderlayObjectError, plan_underlay_drawing, plan_underlay_object_removal,
    plan_underlay_object_transform,
};
use ketchup_model::underlay::hatch_pattern::standard_patterns;
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::paste::{CopiedObjects, plan_underlay_object_paste};
use ketchup_model::underlay::radial_dimension::RadialGrip;
use ketchup_model::underlay::rehatch::{hatch_of, is_kept_as_read};
use ketchup_model::underlay::snap::UnderlaySnapIndex;
use ketchup_model::underlay::trim::plan_trim;
use ketchup_model::underlay::{UnderlayId, UnderlayLines, plan_underlay, weights};

const IDENTITY: [[f64; 3]; 2] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];

/// A drawing in the unit `insunits` (group 70) of `blocks` and `entities`.
fn drawing(insunits: u32, blocks: &str, entities: &str) -> String {
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n9\n$HANDSEED\n5\n1000\n\
         9\n$INSUNITS\n70\n{insunits}\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    )
}

struct Read {
    lines: UnderlayLines,
    document: DocumentStore,
    id: UnderlayId,
}

impl Read {
    fn of(source: &str) -> Self {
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

    fn edits(&self) -> UnderlayEdits {
        (self.document.current().underlay(self.id).unwrap())
            .edits
            .clone()
    }

    /// The lines as drawn now.
    fn drawn(&self) -> UnderlayLines {
        let underlay = self.document.current().underlay(self.id).unwrap().clone();
        self.lines.clone().edited(&underlay.edits, &underlay.layers)
    }

    fn object(&self, handle: u64) -> u32 {
        let at = (self.lines.objects().objects.iter())
            .position(|object| object.parent.is_none() && object.handle == handle)
            .unwrap();
        u32::try_from(at).unwrap()
    }

    /// Applies what `plan` makes of the document and its lines, one Undo step.
    fn edit(
        &mut self,
        plan: impl FnOnce(&Self, &UnderlayLines) -> Result<CommandBatch, UnderlayObjectError>,
    ) {
        let steps = self.document.visible_undo_steps();
        let batch = plan(self, &self.drawn()).unwrap();
        self.document.apply_batch(&batch).unwrap();
        assert_eq!(self.document.visible_undo_steps(), steps + 1);
    }

    /// The points of the lines object `id` draws now, rounded to a micrometre.
    fn runs(&self, id: u32) -> Vec<Vec<[f64; 2]>> {
        let lines = self.drawn();
        let runs = ObjectIndex::new(&lines).own_polylines(id);
        runs.into_iter()
            .map(|run| run.iter().map(|at| at.map(rounded)).collect())
            .collect()
    }
}

fn rounded(value: f64) -> f64 {
    // `+ 0.0` leaves no negative zero.
    (value * 1e3).round() / 1e3 + 0.0
}

fn line(handle: u32, layer: &str, [a, b, c, d]: [f64; 4]) -> String {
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
        ketchup_model::underlay::matching::plan_underlay_match(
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
            &read.lines,
            lines,
            &[wall],
            &by(0.0, 77.0),
            false,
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
    assert_eq!(trim.removed, [[500.0, 2000.0], [500.0, 2010.0]]);
    assert!(took.as_millis() < 250, "{took:?}");
}
