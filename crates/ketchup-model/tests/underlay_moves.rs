//! What goes along when objects of a drawing are moved: the hatch of a closed polyline
//! (R1223og-AN-11), and the datum of an elevation mark only when more than marks is moved
//! (R1223og-AN-7).

use ketchup_model::document::DocumentStore;
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay};
use ketchup_model::underlay::dimension::DimensionStyle;
use ketchup_model::underlay::drawn::DrawnShape;
use ketchup_model::underlay::edits::{
    ObjectTransform, UnderlayEdits, plan_underlay_drawing, plan_underlay_object_transform,
};
use ketchup_model::underlay::elevation_mark::{
    ElevationGrip, ElevationMark, plan_underlay_elevation_mark,
};
use ketchup_model::underlay::hatch_pattern::standard_patterns;
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::objects::Affine;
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
        let read = read_dxf_underlay(DRAWING.as_bytes(), DxfImportOptions::new(None)).unwrap();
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
        self.lines().elevation_mark(&self.edits(), id).unwrap()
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
