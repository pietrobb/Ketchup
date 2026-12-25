//! What goes along when objects of a drawing are moved: the hatch of a closed polyline
//! (R1223og-AN-11), and the datum of an elevation mark only when more than marks is moved
//! (R1223og-AN-7).

use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay};
use ketchup_model::underlay::colors::{ObjectColor, plan_underlay_color};
use ketchup_model::underlay::dimension::DimensionStyle;
use ketchup_model::underlay::drawn::DrawnShape;
use ketchup_model::underlay::edits::{
    ObjectTransform, UnderlayEdits, plan_underlay_drawing, plan_underlay_object_copies,
    plan_underlay_object_transform,
};
use ketchup_model::underlay::elevation_mark::{
    ElevationGrip, ElevationMark, plan_underlay_elevation_mark,
};
use ketchup_model::underlay::hatch_pattern::standard_patterns;
use ketchup_model::underlay::layering::plan_underlay_layer;
use ketchup_model::underlay::leader::{Leader, plan_underlay_leader};
use ketchup_model::underlay::line_edit::{LineEdit, is_straight_line, plan_underlay_line_edit};
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::objects::Affine;
use ketchup_model::underlay::placement::plan_underlay_fit;
use ketchup_model::underlay::rehatch::hatch_of;
use ketchup_model::underlay::{UnderlayId, UnderlayLines, plan_underlay};

/// A square of 1000 with a solid hatch in it, object 0 and 1; a level of +3,150 written as
/// an ordinate dimension over the datum at (0, 0), object 2 with its block; a wall last.
const DRAWING: &str = concat!(
    "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1018\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
    "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n8\n0\n2\n*D1\n70\n1\n10\n0\n20\n0\n",
    "0\nLINE\n8\n0\n10\n5000\n20\n3400\n11\n5900\n21\n3400\n",
    "0\nTEXT\n8\n0\n10\n5500\n20\n3500\n40\n125\n1\n+3,150\n0\nENDBLK\n8\n0\n0\nENDSEC\n",
    "0\nSECTION\n2\nENTITIES\n",
    "0\nLWPOLYLINE\n5\n10\n100\nAcDbEntity\n8\nwalls\n100\nAcDbPolyline\n90\n4\n70\n1\n",
    "10\n0\n20\n0\n10\n1000\n20\n0\n10\n1000\n20\n1000\n10\n0\n20\n1000\n",
    "0\nHATCH\n5\n20\n100\nAcDbEntity\n8\nwalls\n100\nAcDbHatch\n10\n0\n20\n0\n30\n0\n2\nSOLID\n",
    "70\n1\n71\n0\n91\n1\n92\n3\n72\n0\n73\n1\n93\n4\n10\n0\n20\n0\n10\n1000\n20\n0\n",
    "10\n1000\n20\n1000\n10\n0\n20\n1000\n97\n0\n75\n0\n76\n1\n98\n0\n",
    "0\nDIMENSION\n5\n30\n100\nAcDbEntity\n8\nwalls\n100\nAcDbDimension\n2\n*D1\n10\n0\n20\n0\n",
    "11\n5500\n21\n3500\n70\n166\n1\n+3,150\n42\n3150\n100\nAcDbOrdinateDimension\n",
    "13\n5000\n23\n3150\n14\n5500\n24\n3400\n",
    "0\nLINE\n5\n40\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n10\n5000\n20\n0\n11\n5000\n21\n6000\n",
    "0\nENDSEC\n0\nEOF\n",
);

struct Moved {
    document: DocumentStore,
    id: UnderlayId,
    read: UnderlayLines,
}

impl Moved {
    fn new() -> Self {
        Self::of(DRAWING)
    }

    fn of(drawing: &str) -> Self {
        let read = read_dxf_underlay(drawing.as_bytes(), DxfImportOptions::new(None)).unwrap();
        let mut document = DocumentStore::new();
        let (batch, id) = plan_underlay(
            &document.current(),
            "plan",
            &read.layers,
            &[],
            sha256_bytes(&read.lines.encode()),
            [0.0, 0.0],
            None,
        )
        .unwrap();
        document.apply_batch(&batch).unwrap();
        Self {
            document,
            id,
            read: read.lines,
        }
    }

    fn edits(&self) -> UnderlayEdits {
        self.document
            .current()
            .underlay(self.id)
            .unwrap()
            .edits
            .clone()
    }

    fn lines(&self) -> UnderlayLines {
        let underlay = self.document.current().underlay(self.id).unwrap().clone();
        self.read.clone().edited(&underlay.edits, &underlay.layers)
    }

    /// The object of the drawing of `handle`.
    fn object(&self, handle: u64) -> u32 {
        let found = (self.read.objects().objects.iter())
            .position(|object| object.parent.is_none() && object.handle == handle);
        u32::try_from(found.unwrap()).unwrap()
    }

    /// The object drawn last.
    fn last(&self) -> u32 {
        u32::try_from(self.lines().objects().objects.len() - 1).unwrap()
    }

    fn transform(&mut self, ids: &[u32], map: &Affine, copy: bool) {
        let known = standard_patterns();
        let transform = if copy {
            ObjectTransform::Copy { read: &self.read }
        } else {
            ObjectTransform::Move { known: &known }
        };
        let current = self.document.current();
        let batch =
            plan_underlay_object_transform(&current, self.id, &self.lines(), ids, map, transform);
        self.document.apply_batch(&batch.unwrap()).unwrap();
    }

    /// Places the drawing `scale` times larger.
    fn fit(&mut self, scale: f64) {
        let current = self.document.current();
        let to = [[0.0, 0.0], [1000.0 * scale, 0.0]];
        let (batch, _) =
            plan_underlay_fit(&current, self.id, [[0.0, 0.0], [1000.0, 0.0]], to, true).unwrap();
        self.document.apply_batch(&batch).unwrap();
    }

    fn line_edit(&mut self, id: u32, edit: LineEdit) {
        let current = self.document.current();
        let batch = plan_underlay_line_edit(&current, self.id, &self.lines(), id, edit, &[]);
        self.document.apply_batch(&batch.unwrap()).unwrap();
    }

    fn draw(&mut self, shape: DrawnShape) -> u32 {
        let current = self.document.current();
        let batch = plan_underlay_drawing(&current, self.id, "walls", vec![shape]).unwrap();
        self.document.apply_batch(&batch).unwrap();
        self.last()
    }

    /// The corners of the first ring of hatch `id`, in order, in whole millimetres.
    fn ring(&self, id: u32) -> Vec<[i64; 2]> {
        let hatch = hatch_of(&self.lines(), &self.edits(), id, &standard_patterns()).unwrap();
        whole(&hatch.rings_mm[0])
    }

    /// The corners object `id` draws, in order, in whole millimetres.
    fn outline(&self, id: u32) -> Vec<[i64; 2]> {
        let lines = self.lines();
        let mut runs = ObjectIndex::new(&lines).own_polylines(id);
        let mut run = runs.remove(0).to_vec();
        run.pop();
        whole(&run)
    }

    fn mark(&self, id: u32) -> ElevationMark {
        let scale = self.document.current().underlay(self.id).unwrap().scale();
        self.lines()
            .elevation_mark(&self.edits(), id, scale)
            .unwrap()
    }
}

#[allow(clippy::cast_possible_truncation)]
fn whole(points: &[[f64; 2]]) -> Vec<[i64; 2]> {
    let mut points = (points.iter())
        .map(|point| point.map(|value| value.round() as i64))
        .collect::<Vec<_>>();
    points.sort_unstable();
    points
}

fn square(at: [f64; 2], side: f64) -> Vec<[f64; 2]> {
    let [x, y] = at;
    vec![[x, y], [x + side, y], [x + side, y + side], [x, y + side]]
}

const fn by(x: f64, y: f64) -> Affine {
    [[1.0, 0.0, x], [0.0, 1.0, y]]
}

#[test]
fn the_hatch_of_a_closed_polyline_goes_with_it() {
    let mut plan = Moved::new();
    let [read_square, read_hatch] = [0x10, 0x20].map(|handle| plan.object(handle));
    let drawn_square = plan.draw(DrawnShape::Polyline {
        points_mm: square([8000.0, 0.0], 500.0),
        closed: true,
    });
    let drawn_hatch = plan.draw(DrawnShape::Hatch {
        rings_mm: vec![square([8000.0, 0.0], 500.0)],
    });
    // A quarter turn about the origin, then 3000 up.
    let turn = [[0.0, -1.0, 0.0], [1.0, 0.0, 3000.0]];
    for (outline, hatch) in [(read_square, read_hatch), (drawn_square, drawn_hatch)] {
        let others = [read_hatch, drawn_hatch].map(|id| plan.ring(id));
        let before = plan.ring(hatch);
        let steps = plan.document.visible_undo_steps();
        for map in [by(700.0, -300.0), turn] {
            let was = plan.outline(outline);
            plan.transform(&[outline], &map, false);
            assert_ne!(plan.outline(outline), was);
            assert_eq!(plan.ring(hatch), plan.outline(outline));
        }
        // That of the other outline stays.
        let after = [read_hatch, drawn_hatch].map(|id| plan.ring(id));
        assert_eq!((0..2).filter(|at| after[*at] != others[*at]).count(), 1);
        assert_eq!(plan.document.visible_undo_steps(), steps + 2);
        plan.document.undo().unwrap();
        plan.document.undo().unwrap();
        assert_eq!(plan.ring(hatch), before);
        assert_eq!(plan.outline(outline), before);

        // Moved with its hatch, both go once; a copy leaves the hatch where it is.
        plan.transform(&[outline, hatch], &by(700.0, 0.0), false);
        assert_eq!(plan.ring(hatch), plan.outline(outline));
        plan.document.undo().unwrap();
        plan.transform(&[outline], &by(700.0, 0.0), true);
        assert_eq!(plan.ring(hatch), before);
        plan.document.undo().unwrap();
    }
}

/// Two tiles side by side moved by a tile's width: the first comes to lie where the second
/// was, and its hatch goes that far, not twice.
#[test]
fn tiles_moved_onto_each_others_places_keep_their_hatches() {
    let mut plan = Moved::new();
    let tiles = [0.0, 100.0].map(|x| {
        let outline = plan.draw(DrawnShape::Polyline {
            points_mm: square([x, 7000.0], 100.0),
            closed: true,
        });
        let hatch = plan.draw(DrawnShape::Hatch {
            rings_mm: vec![square([x, 7000.0], 100.0)],
        });
        (outline, hatch)
    });
    plan.transform(&tiles.map(|(outline, _)| outline), &by(100.0, 0.0), false);
    for ((outline, hatch), x) in tiles.into_iter().zip([100.0, 200.0]) {
        assert_eq!(plan.ring(hatch), whole(&square([x, 7000.0], 100.0)));
        assert_eq!(plan.ring(hatch), plan.outline(outline));
    }
}

#[test]
fn an_elevation_mark_moved_alone_marks_the_level_it_lies_on() {
    let mut plan = Moved::new();
    let style = DimensionStyle::for_scale(50.0);
    let mark = ElevationMark::beside([4000.0, 3150.0], [0.0, 0.0], 0.0, style);
    let current = plan.document.current();
    let batch = plan_underlay_elevation_mark(&current, plan.id, "walls", mark).unwrap();
    plan.document.apply_batch(&batch).unwrap();
    let drawn = plan.last();
    let (read, wall) = (plan.object(0x30), plan.object(0x40));
    assert_eq!(plan.mark(read).text(), "+3,150");
    for id in [drawn, read] {
        let as_was = plan.mark(id);
        let steps = plan.document.visible_undo_steps();
        plan.transform(&[id], &by(0.0, 500.0), false);
        assert_eq!(plan.mark(id).text(), "+3,650");
        // Its grip then goes on from the datum it had.
        let [x, y] = plan.mark(id).point_mm;
        let raised = plan
            .mark(id)
            .with_grip_at(ElevationGrip::Point, [x, y + 100.0]);
        assert_eq!(raised.text(), "+3,750");
        plan.document.undo().unwrap();
        assert_eq!(plan.document.visible_undo_steps(), steps);
        assert_eq!(plan.mark(id), as_was);

        // Along its level, turned, or with a wall of its section it keeps the level.
        plan.transform(&[id], &by(700.0, 0.0), false);
        assert_eq!(plan.mark(id).text(), "+3,150");
        plan.transform(&[id, wall], &by(0.0, 9000.0), false);
        assert_eq!(plan.mark(id).text(), "+3,150");
        let [x, y] = plan.mark(id).point_mm;
        let raised = plan
            .mark(id)
            .with_grip_at(ElevationGrip::Point, [x, y + 100.0]);
        assert_eq!(raised.text(), "+3,250");
        plan.document.undo().unwrap();
        plan.document.undo().unwrap();
    }
    // Two marks moved without anything else are both counted anew.
    plan.transform(&[read, drawn], &by(0.0, -150.0), false);
    assert_eq!([read, drawn].map(|id| plan.mark(id).text()), ["+3,000"; 2]);
}

/// A read level moved alone is drawn anew as one object, without its block: what is copied
/// with it keeps its look in every copy, not only in the first (R1223og-UL-G9).
#[test]
fn every_copy_keeps_its_looks_beside_a_dimension_drawn_anew() {
    let mut plan = Moved::new();
    let [square, hatch, mark, wall] = [0x10, 0x20, 0x30, 0x40].map(|handle| plan.object(handle));
    plan.transform(&[mark], &by(0.0, 500.0), false);
    // The hatch goes with its outline: it is an edited one then. So does the datum of the
    // mark, on its corner: the level is 200 less above it.
    plan.transform(&[square], &by(0.0, 200.0), false);
    let current = plan.document.current();
    let red = ObjectColor::True([255, 0, 0]);
    let batch = plan_underlay_color(&current, plan.id, &plan.lines(), &[wall], red).unwrap();
    plan.document.apply_batch(&batch).unwrap();

    let ring = plan.ring(hatch);
    let lines = plan.lines();
    let first = u32::try_from(lines.objects().objects.len()).unwrap();
    let maps = [1.0, 2.0, 3.0].map(|at| by(0.0, at * 20_000.0));
    let batch = plan_underlay_object_copies(
        &plan.document.current(),
        plan.id,
        (&plan.read, &lines),
        &[hatch, mark, wall].into(),
        &maps,
    );
    plan.document.apply_batch(&batch.unwrap()).unwrap();
    let edits = plan.edits();
    for (at, map) in (0_u32..).zip(&maps) {
        let [hatch, mark, wall] = [0, 1, 2].map(|of| first + at * 3 + of);
        let moved = (ring.iter())
            .map(|[x, y]| [*x, y + i64::from(at + 1) * 20_000])
            .collect::<Vec<_>>();
        assert_eq!(plan.ring(hatch), moved, "copy {at}");
        assert_eq!(plan.mark(mark).text(), "+3,450");
        assert_eq!(edits.colored_objects.get(&wall), Some(&red), "copy {at}");
        assert_eq!(
            plan.lines().objects().objects[wall as usize].kind.name(),
            "LINE"
        );
        assert!(map[1][2] > 0.0);
    }
    assert_eq!(edits.colored_objects.len(), 4);
    assert_eq!(edits.rehatched_objects.len(), 4);
}

/// The room 0..1000 with its hatch, cut into by a footing across its top side.
fn room_with_a_footing(plan: &mut Moved) -> [u32; 3] {
    let room = plan.draw(DrawnShape::Polyline {
        points_mm: square([8000.0, 0.0], 1000.0),
        closed: true,
    });
    let footing = plan.draw(DrawnShape::Polyline {
        points_mm: square([8400.0, 900.0], 200.0),
        closed: true,
    });
    let hatch = plan.draw(DrawnShape::Hatch {
        rings_mm: vec![vec![
            [8000.0, 0.0],
            [9000.0, 0.0],
            [9000.0, 1000.0],
            [8600.0, 1000.0],
            [8600.0, 900.0],
            [8400.0, 900.0],
            [8400.0, 1000.0],
            [8000.0, 1000.0],
        ]],
    });
    [room, footing, hatch]
}

/// The notch another outline cuts goes with the area, whether that outline goes along or
/// not: the hatch keeps its shape.
#[test]
fn a_hatch_with_a_notch_moves_whole_with_its_room() {
    let mut plan = Moved::new();
    let [room, footing, hatch] = room_with_a_footing(&mut plan);
    let was = plan.ring(hatch);
    let moved = (was.iter())
        .map(|[x, y]| [x + 3000, y - 500])
        .collect::<Vec<_>>();
    for ids in [vec![room, footing], vec![room]] {
        plan.transform(&ids, &by(3000.0, -500.0), false);
        assert_eq!(plan.ring(hatch), moved, "{ids:?}");
        plan.document.undo().unwrap();
        assert_eq!(plan.ring(hatch), was);
    }
    // The footing alone bounds only the notch.
    plan.transform(&[footing], &by(100.0, 0.0), false);
    assert_eq!(plan.ring(hatch), was);
}

/// A column flush with the side of a room, all its corners on the ring of the hatch: along
/// the side the notch goes with it, and pulled off the side it would tear the hatch, which
/// stays then.
#[test]
fn a_hatch_is_not_torn_by_a_column_taken_off_its_side() {
    let mut plan = Moved::new();
    plan.draw(DrawnShape::Polyline {
        points_mm: square([8000.0, 0.0], 1000.0),
        closed: true,
    });
    let column = plan.draw(DrawnShape::Polyline {
        points_mm: square([8400.0, 0.0], 200.0),
        closed: true,
    });
    let ring = |x: f64| {
        vec![
            [8000.0, 0.0],
            [x, 0.0],
            [x, 200.0],
            [x + 200.0, 200.0],
            [x + 200.0, 0.0],
            [9000.0, 0.0],
            [9000.0, 1000.0],
            [8000.0, 1000.0],
        ]
    };
    let hatch = plan.draw(DrawnShape::Hatch {
        rings_mm: vec![ring(8400.0)],
    });
    plan.transform(&[column], &by(100.0, 0.0), false);
    assert_eq!(plan.ring(hatch), whole(&ring(8500.0)));
    plan.document.undo().unwrap();
    plan.transform(&[column], &by(0.0, 300.0), false);
    assert_eq!(plan.ring(hatch), whole(&ring(8400.0)));
}

/// A room moved off a column that stays has no hole of it left behind.
#[test]
fn a_hole_of_a_hatch_goes_with_its_area_when_that_leaves_it() {
    let mut plan = Moved::new();
    let room = plan.draw(DrawnShape::Polyline {
        points_mm: square([8000.0, 0.0], 1000.0),
        closed: true,
    });
    let hole = square([8400.0, 400.0], 200.0);
    let hatch = plan.draw(DrawnShape::Hatch {
        rings_mm: vec![square([8000.0, 0.0], 1000.0), hole.clone()],
    });
    let holes = |plan: &Moved| {
        let hatch = hatch_of(&plan.lines(), &plan.edits(), hatch, &standard_patterns());
        whole(&hatch.unwrap().rings_mm[1])
    };
    plan.transform(&[room], &by(100.0, 0.0), false);
    assert_eq!(holes(&plan), whole(&hole));
    plan.document.undo().unwrap();
    plan.transform(&[room], &by(5000.0, 0.0), false);
    assert_eq!(holes(&plan), whole(&square([13_400.0, 400.0], 200.0)));
}

/// An outline in a dashed linetype is read as one line for each side, and is one outline.
#[test]
fn the_hatch_of_a_dashed_outline_goes_with_it() {
    let tables = concat!(
        "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n70\n1\n0\nLTYPE\n2\nDASHED\n70\n0\n",
        "3\nDashed\n72\n65\n73\n2\n40\n150.0\n49\n100.0\n74\n0\n49\n-50.0\n74\n0\n",
        "0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n",
    );
    let dashed = DRAWING.replace("0\nSECTION\n2\nBLOCKS\n", tables).replacen(
        "100\nAcDbEntity\n8\nwalls\n",
        "100\nAcDbEntity\n8\nwalls\n6\nDASHED\n",
        1,
    );
    let mut plan = Moved::of(&dashed);
    let [outline, hatch] = [0x10, 0x20].map(|handle| plan.object(handle));
    let runs = ObjectIndex::new(&plan.lines()).own_polylines(outline).len();
    assert_eq!(runs, 4);
    plan.transform(&[outline], &by(1000.0, 0.0), false);
    assert_eq!(plan.ring(hatch), whole(&square([1000.0, 0.0], 1000.0)));
}

/// A section plotted at 1 : 50, its level read from the text: the mark counts the lines as
/// its own text does, or as the drawing is placed where the text tells no scale.
#[test]
fn a_read_level_of_a_drawing_plotted_to_scale_moves_by_the_size_of_the_model() {
    let plotted = DRAWING.replace("42\n3150\n", "42\n63\n").replace(
        "23\n3150\n14\n5500\n24\n3400\n",
        "23\n63\n14\n5500\n24\n68\n",
    );
    // From a datum of 1,000 the text tells no scale.
    let offset = plotted.replace("+3,150", "+4,150");
    // Beside another level, 30 up and marked +1,500, the two tell it.
    let another = concat!(
        "0\nDIMENSION\n5\n50\n100\nAcDbEntity\n8\nwalls\n100\nAcDbDimension\n2\n*D1\n",
        "10\n0\n20\n0\n11\n5500\n21\n36\n70\n166\n1\n+1,500\n42\n30\n",
        "100\nAcDbOrdinateDimension\n13\n5000\n23\n30\n14\n5500\n24\n35\n",
        "0\nLINE\n5\n40\n",
    );
    let two = plotted.replace("0\nLINE\n5\n40\n", another);
    for (drawing, scale, [first, moved, dragged]) in [
        (&plotted, 50.0, ["+3,150", "+3,650", "+3,750"]),
        (&offset, 50.0, ["+4,150", "+4,650", "+4,750"]),
        // Not placed to scale, it counts as its own text does.
        (&two, 1.0, ["+3,150", "+3,650", "+3,750"]),
    ] {
        let mut plan = Moved::of(drawing);
        plan.fit(scale);
        let mark = plan.object(0x30);
        assert_eq!(plan.mark(mark).text(), first);
        plan.transform(&[mark], &by(0.0, 10.0), false);
        assert_eq!(plan.mark(mark).text(), moved, "{scale}");
        let raise = |plan: &Moved, by: f64| {
            let now = plan.mark(mark);
            let [x, y] = now.point_mm;
            now.with_grip_at(ElevationGrip::Point, [x, y + by]).text()
        };
        assert_eq!(raise(&plan, 2.0), dragged, "{scale}");
    }
    // Placed twice as large later, the text stays and the next move counts the model anew.
    let mut plan = Moved::of(&offset);
    plan.fit(50.0);
    let mark = plan.object(0x30);
    plan.transform(&[mark], &by(0.0, 10.0), false);
    plan.fit(2.0);
    assert_eq!(plan.mark(mark).text(), "+4,650");
    plan.transform(&[mark], &by(0.0, 10.0), false);
    assert_eq!(plan.mark(mark).text(), "+5,650");
}

/// A parallel of a line and the second piece of a trimmed one lie on the layer and have the
/// color the line was given.
#[test]
fn a_parallel_and_a_trimmed_piece_keep_what_the_line_was_given() {
    let mut plan = Moved::new();
    let wall = plan.object(0x40);
    let red = ObjectColor::True([255, 0, 0]);
    let batch = plan_underlay_color(
        &plan.document.current(),
        plan.id,
        &plan.lines(),
        &[wall],
        red,
    );
    plan.document.apply_batch(&batch.unwrap()).unwrap();
    let batch = plan_underlay_layer(
        &plan.document.current(),
        plan.id,
        &plan.lines(),
        &[wall],
        "0",
    );
    plan.document.apply_batch(&batch.unwrap()).unwrap();
    let looks = |plan: &Moved, id: u32| {
        let lines = plan.lines();
        let object = &lines.objects().objects[usize::try_from(id).unwrap()];
        (
            lines.objects().layer_name(object).to_owned(),
            plan.edits().colored_objects.get(&id).copied(),
        )
    };
    let given = ("0".to_owned(), Some(red));
    assert_eq!(looks(&plan, wall), given);
    plan.line_edit(
        wall,
        LineEdit::Offset {
            distance_mm: Some(150.0),
            side_mm: [9000.0, 100.0],
        },
    );
    assert_eq!(looks(&plan, plan.last()), given);
    for y in [2000.0, 4000.0] {
        plan.draw(DrawnShape::Polyline {
            points_mm: vec![[4000.0, y], [6000.0, y]],
            closed: false,
        });
    }
    plan.line_edit(
        wall,
        LineEdit::Trim {
            pick_mm: [5000.0, 3000.0],
        },
    );
    assert_eq!(looks(&plan, plan.last()), given);
}

/// What a tool takes as a straight line its edit takes too: a leader of two points draws
/// one line, and is none.
#[test]
fn a_leader_is_no_straight_line() {
    let mut plan = Moved::new();
    let leader = Leader::new(vec![[2000.0, 2000.0], [3000.0, 3000.0]], "n", 100.0, 125.0);
    let batch = plan_underlay_leader(&plan.document.current(), plan.id, "walls", leader);
    plan.document.apply_batch(&batch.unwrap()).unwrap();
    let straight = |id| is_straight_line(&plan.lines(), &plan.edits(), id);
    assert!(!straight(plan.last()));
    assert!(straight(plan.object(0x40)));
}
