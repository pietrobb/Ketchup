//! Arcs of a drawing as they are edited, and the curves and blocks its lines are trimmed at
//! (review R1223og UL-9, UL-12).

use std::collections::BTreeSet;

use crate::underlay_kept_as_read::{Read, drawing, line, rounded};
use ketchup_model::document::{CanonicalCommand, CommandBatch};
use ketchup_model::underlay::arc_edit::ArcShape;
use ketchup_model::underlay::colors::ObjectColor;
use ketchup_model::underlay::drawn::DrawnShape;
use ketchup_model::underlay::edits::{UnderlayObjectError, plan_underlay_drawing};
use ketchup_model::underlay::line_edit::{LineEdit, plan_underlay_line_edit};
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::trim::{plan_trim, trim_span};

/// A block DOOR of a leaf across its base point and a circle beside it.
const DOOR: &str = "0\nBLOCK\n5\nB0\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockBegin\n2\nDOOR\n70\n0\n\
     10\n0\n20\n0\n3\nDOOR\n1\n\n\
     0\nLINE\n5\nB1\n100\nAcDbEntity\n8\nleaf\n100\nAcDbLine\n10\n0\n20\n-50\n11\n0\n21\n50\n\
     0\nCIRCLE\n5\nB2\n100\nAcDbEntity\n8\nleaf\n100\nAcDbCircle\n10\n200\n20\n0\n40\n30\n\
     0\nENDBLK\n5\nB9\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockEnd\n";

fn door(x: f64) -> String {
    format!(
        "0\nINSERT\n5\n20\n100\nAcDbEntity\n8\nwalls\n100\nAcDbBlockReference\n2\nDOOR\n10\n{x}\n20\n0\n"
    )
}

fn arc(handle: u32, more: &str, [x, y, r, start, end]: [f64; 5]) -> String {
    format!(
        "0\nARC\n5\n{handle:X}\n100\nAcDbEntity\n8\nwalls\n{more}100\nAcDbCircle\n10\n{x}\n20\n{y}\n40\n{r}\n\
         100\nAcDbArc\n50\n{start}\n51\n{end}\n"
    )
}

/// R1223og-UL-9: Trim did not cut at the lines of blocks, ellipses and splines, at which
/// Extend stopped, and Extend stopped at the chords of a circle.
#[test]
fn a_line_is_trimmed_where_it_would_be_extended_to() {
    let spline = "0\nSPLINE\n5\n20\n100\nAcDbEntity\n8\nwalls\n100\nAcDbSpline\n70\n8\n71\n3\n72\n8\n73\n4\n74\n0\n\
         40\n0\n40\n0\n40\n0\n40\n0\n40\n1\n40\n1\n40\n1\n40\n1\n\
         10\n450\n20\n-90\n10\n550\n20\n-30\n10\n450\n20\n30\n10\n550\n20\n90\n";
    let ellipse = "0\nELLIPSE\n5\n20\n100\nAcDbEntity\n8\nwalls\n100\nAcDbEllipse\n10\n600\n20\n0\n\
         11\n100\n21\n0\n40\n0.3\n41\n0\n42\n6.283185307179586\n";
    let bulged = "0\nLWPOLYLINE\n5\n20\n100\nAcDbEntity\n8\nwalls\n100\nAcDbPolyline\n90\n2\n70\n0\n\
         10\n600\n20\n-100\n42\n-1\n10\n600\n20\n100\n";
    let circle = "0\nCIRCLE\n5\n20\n100\nAcDbEntity\n8\nwalls\n100\nAcDbCircle\n10\n567.3\n20\n21\n40\n70.5\n";
    let on_circle = 567.3 - (70.5_f64 * 70.5 - 21.0 * 21.0).sqrt();
    for (kind, across, at) in [
        (
            "line",
            line(0x20, "walls", [500.0, -9.0, 500.0, 9.0]),
            500.0,
        ),
        ("block", door(500.0), 500.0),
        ("circle in a block", door(330.0), 330.0),
        ("spline", spline.to_owned(), 500.0),
        ("ellipse", ellipse.to_owned(), 500.0),
        ("circle", circle.to_owned(), on_circle),
        (
            "arc",
            arc(0x20, "", [600.0, 0.0, 100.0, 90.0, 270.0]),
            500.0,
        ),
        ("bulged polyline", bulged.to_owned(), 500.0),
    ] {
        let of =
            |wall: [f64; 4]| Read::of(&drawing(4, DOOR, &(line(0x10, "walls", wall) + &across)));
        let long = of([0.0, 0.0, 1000.0, 0.0]);
        let current = long.document.current();
        let trimmed = trim_span(
            &current,
            current.underlay(long.id).unwrap(),
            &long.lines,
            &ObjectIndex::new(&long.lines),
            long.object(0x10),
            [10.0, 0.0],
            &BTreeSet::new(),
        )
        .unwrap_or_else(|error| panic!("{kind}: {error}"));
        let removed = trimmed.removed.iter().map(|at| at.map(rounded));
        let removed = removed.collect::<Vec<_>>();
        // An ellipse is kept by its chords.
        let within = if kind == "ellipse" { 0.2 } else { 1e-3 };
        assert!((removed[1][0] - at).abs() < within, "{kind}: {removed:?}");
        assert_eq!(removed, [[0.0, 0.0], [removed[1][0], 0.0]], "{kind}");

        let mut short = of([0.0, 0.0, 20.0, 0.0]);
        let wall = short.object(0x10);
        let edit = LineEdit::Extend {
            pick_mm: [19.0, 0.0],
        };
        short.edit(|read, lines| {
            plan_underlay_line_edit(&read.document.current(), read.id, lines, wall, edit, &[])
        });
        assert_eq!(short.runs(wall), [removed], "{kind}");
    }
}

/// Between a leaf and the circle of one block, and with the block alone chosen to cut; a
/// layer hidden in Kečup cuts nothing.
#[test]
fn a_block_cuts_by_each_of_its_shown_lines_and_is_chosen_whole() {
    let source = drawing(
        4,
        DOOR,
        &(line(0x10, "walls", [0.0, 0.0, 1000.0, 0.0])
            + &line(0x11, "walls", [400.0, -9.0, 400.0, 9.0])
            + &door(300.0)),
    );
    let mut read = Read::of(&source);
    let [wall, insert] = [0x10, 0x20].map(|handle| read.object(handle));
    let removed = |read: &Read, at: f64, chosen: &[u32]| {
        let current = read.document.current();
        let boundaries = chosen.iter().map(|object| (read.id, *object)).collect();
        trim_span(
            &current,
            current.underlay(read.id).unwrap(),
            &read.lines,
            &ObjectIndex::new(&read.lines),
            wall,
            [at, 0.0],
            &boundaries,
        )
        .map(|trim| [trim.removed[0][0], trim.removed[1][0]].map(rounded))
        .map_err(|error| error.to_string())
    };
    assert_eq!(removed(&read, 350.0, &[]), Ok([300.0, 400.0]));
    assert_eq!(removed(&read, 350.0, &[insert]), Ok([300.0, 470.0]));
    assert_eq!(removed(&read, 500.0, &[insert]), Ok([470.0, 530.0]));

    let current = read.document.current();
    let leaf = (current.underlay(read.id).unwrap().layers.iter())
        .find(|layer| layer.name == "leaf")
        .unwrap()
        .tag;
    let hide = CanonicalCommand::SetTagVisibility {
        id: leaf,
        visible: false,
    };
    (read.document)
        .apply_batch(&CommandBatch::new(vec![hide]))
        .unwrap();
    assert_eq!(removed(&read, 350.0, &[]), Ok([0.0, 400.0]));
}

fn shown(read: &Read, id: u32) -> [f64; 5] {
    let arc = (read.drawn().arc(&read.edits(), id)).expect("an arc");
    let ArcShape {
        center_mm: [x, y],
        radius_mm,
        start_deg,
        end_deg,
    } = arc;
    [
        x,
        y,
        radius_mm,
        start_deg.rem_euclid(360.0),
        end_deg.rem_euclid(360.0),
    ]
    .map(rounded)
}

fn move_end(
    read: &Read,
    id: u32,
    end_mm: [f64; 2],
    to_mm: [f64; 2],
) -> Result<CommandBatch, UnderlayObjectError> {
    let edit = LineEdit::MoveEnd { end_mm, to_mm };
    plan_underlay_line_edit(
        &read.document.current(),
        read.id,
        &read.drawn(),
        id,
        edit,
        &[],
    )
}

/// R1223og-UL-12: an end of an arc turns about its centre, across the zero angle too, its
/// radius and its other end staying; one of the file keeps its look and is written as an ARC.
#[test]
fn an_end_of_an_arc_turns_about_its_centre() {
    let look = "6\nDASHED\n62\n1\n370\n50\n";
    let source = drawing(4, "", &arc(0x10, look, [100.0, 100.0, 50.0, 270.0, 90.0]));
    let mut read = Read::of(&source);
    let id = read.object(0x10);
    assert_eq!(shown(&read, id), [100.0, 100.0, 50.0, 270.0, 90.0]);
    read.edit(|read, _| move_end(read, id, [100.0, 50.0], [20.0, 100.0]));
    let now = u32::try_from(read.drawn().objects().objects.len() - 1).unwrap();
    assert_eq!(shown(&read, now), [100.0, 100.0, 50.0, 180.0, 90.0]);
    assert!(read.drawn().objects().objects[usize::try_from(id).unwrap()].removed);
    let edits = read.edits();
    assert_eq!(
        edits.colored_objects.get(&now),
        Some(&ObjectColor::Index(1))
    );
    assert_eq!(edits.weighted_objects.get(&now), Some(&50));

    // Drawn in Kečup now, it keeps its id; its end goes over the zero angle.
    read.edit(|read, _| move_end(read, now, [100.0, 150.0], [150.0, 50.0]));
    let again = u32::try_from(read.drawn().objects().objects.len() - 1).unwrap();
    assert_eq!(again, now);
    assert_eq!(shown(&read, now), [100.0, 100.0, 50.0, 180.0, 315.0]);

    let written = read.written(&source);
    let arcs = (0..u32::try_from(written.lines.objects().objects.len()).unwrap())
        .filter(|id| written.lines.read_arc(*id).is_some())
        .collect::<Vec<_>>();
    assert_eq!(arcs.len(), 1);
    assert_eq!(shown(&written, arcs[0]), [100.0, 100.0, 50.0, 180.0, 315.0]);

    // Onto its other end or its centre there is no arc.
    for to in [[0.0, 100.0], [100.0, 100.0]] {
        assert!(matches!(
            move_end(&read, now, [135.0, 65.0], to),
            Err(UnderlayObjectError::InvalidShape(_))
        ));
    }
}

/// An arc a copy or a move mapped, mirrored too, is edited where it is now.
#[test]
fn a_mirrored_arc_is_edited_where_it_lies() {
    use ketchup_model::underlay::edits::{ObjectTransform, plan_underlay_object_transform};
    let mut read = Read::of(&drawing(
        4,
        "",
        &arc(0x10, "", [100.0, 0.0, 50.0, 0.0, 90.0]),
    ));
    let id = read.object(0x10);
    let mirror = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    read.edit(|read, lines| {
        let how = ObjectTransform::Move { known: &[] };
        let current = read.document.current();
        plan_underlay_object_transform(&current, read.id, lines, &[id], &mirror, how)
    });
    assert_eq!(shown(&read, id), [-100.0, 0.0, 50.0, 90.0, 180.0]);
    read.edit(|read, _| move_end(read, id, [-150.0, 0.0], [-100.0, -80.0]));
    let now = u32::try_from(read.drawn().objects().objects.len() - 1).unwrap();
    assert_eq!(shown(&read, now), [-100.0, 0.0, 50.0, 90.0, 270.0]);
}

/// An arc drawn on a line's end is trimmed as before by a line drawn across it.
#[test]
fn a_piece_of_a_trimmed_arc_has_an_end_to_turn() {
    let mut read = Read::of(&drawing(
        4,
        "",
        &(arc(0x10, "", [0.0, 0.0, 100.0, 0.0, 180.0])),
    ));
    let across = DrawnShape::Polyline {
        points_mm: vec![[0.0, 50.0], [0.0, 150.0]],
        closed: false,
    };
    read.edit(|read, _| {
        plan_underlay_drawing(&read.document.current(), read.id, "walls", vec![across])
    });
    let id = read.object(0x10);
    read.edit(|read, lines| {
        let current = read.document.current();
        let at = [80.0, 60.0];
        Ok(plan_trim(&current, read.id, lines, id, at, &BTreeSet::new()).unwrap())
    });
    let piece = u32::try_from(read.drawn().objects().objects.len() - 1).unwrap();
    assert_eq!(shown(&read, piece), [0.0, 0.0, 100.0, 90.0, 180.0]);
    read.edit(|read, _| move_end(read, piece, [0.0, 100.0], [70.0, 70.0]));
    assert_eq!(shown(&read, piece), [0.0, 0.0, 100.0, 45.0, 180.0]);
}
