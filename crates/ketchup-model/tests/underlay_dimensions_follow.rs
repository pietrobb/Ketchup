//! The dimensions, elevation marks and leaders of a drawing go along with the lines they
//! measure, and one whose lines are gone is found (R1223og-AN-G1).

use std::collections::BTreeSet;
use std::sync::Arc;

use ketchup_model::document::{CommandBatch, DocumentStore, Snapshot};
use ketchup_model::graph::sha256_bytes;
use ketchup_model::import::{DxfImportOptions, read_dxf_underlay, write_edited_dxf};
use ketchup_model::underlay::angular_dimension::{
    AngularDimension, plan_underlay_angular_dimension,
};
use ketchup_model::underlay::dimension::{
    DimensionStyle, LinearDimension, plan_underlay_dimension,
};
use ketchup_model::underlay::drawn::DrawnShape;
use ketchup_model::underlay::edits::{
    ObjectTransform, UnderlayEdits, UnderlayObjectError, plan_underlay_drawing,
    plan_underlay_object_removal, plan_underlay_object_transform,
};
use ketchup_model::underlay::elevation_mark::{ElevationMark, plan_underlay_elevation_mark};
use ketchup_model::underlay::follow_dimensions::{followed_dimensions, kept_as_read};
use ketchup_model::underlay::leader::{Leader, plan_underlay_leader};
use ketchup_model::underlay::line_edit::{LineEdit, plan_underlay_line_edit};
use ketchup_model::underlay::loose_dimensions::{
    MeasuredEnd, ShownDrawing, loose_ends, newly_loose,
};
use ketchup_model::underlay::object_query::ObjectTree;
use ketchup_model::underlay::objects::{Affine, ObjectDetail};
use ketchup_model::underlay::radial_dimension::{
    RadialDimension, RadialKind, plan_underlay_radial_dimension,
};
use ketchup_model::underlay::read_dimension::ReadDimension;
use ketchup_model::underlay::trim::plan_trim;
use ketchup_model::underlay::{UnderlayId, UnderlayLines, plan_underlay};

/// A line of 1000 (10) with its dimension (20) 300 above it; a radius dimension of a kind
/// Kečup keeps as read, an ordinate along X (30), at the end of the line; a column, a square
/// block of 200 (40) at (5000, 0); a short line on a layer of its own (50).
const DRAWING: &str = concat!(
    "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
    "0\nSECTION\n2\nBLOCKS\n",
    "0\nBLOCK\n8\n0\n2\n*D1\n70\n1\n10\n0\n20\n0\n3\n*D1\n",
    "0\nLINE\n8\ndims\n10\n0\n20\n300\n11\n1000\n21\n300\n",
    "0\nTEXT\n8\ndims\n10\n400\n20\n350\n40\n125\n1\n1000\n0\nENDBLK\n8\n0\n",
    "0\nBLOCK\n8\n0\n2\n*D2\n70\n1\n10\n0\n20\n0\n3\n*D2\n",
    "0\nLINE\n8\ndims\n10\n1000\n20\n0\n11\n1000\n21\n-400\n",
    "0\nTEXT\n8\ndims\n10\n1000\n20\n-600\n40\n125\n1\n1000\n0\nENDBLK\n8\n0\n",
    "0\nBLOCK\n8\n0\n2\nCOLUMN\n70\n0\n10\n0\n20\n0\n3\nCOLUMN\n",
    "0\nLINE\n8\n0\n10\n0\n20\n0\n11\n200\n21\n0\n0\nLINE\n8\n0\n10\n200\n20\n0\n11\n200\n21\n200\n",
    "0\nLINE\n8\n0\n10\n200\n20\n200\n11\n0\n21\n200\n0\nLINE\n8\n0\n10\n0\n20\n200\n11\n0\n21\n0\n",
    "0\nENDBLK\n8\n0\n0\nENDSEC\n",
    "0\nSECTION\n2\nENTITIES\n",
    "0\nLINE\n5\n10\n8\nwalls\n10\n0\n20\n0\n11\n1000\n21\n0\n",
    "0\nDIMENSION\n5\n20\n8\ndims\n2\n*D1\n10\n0\n20\n300\n11\n400\n21\n350\n70\n32\n",
    "13\n0\n23\n0\n14\n1000\n24\n0\n42\n1000\n",
    "0\nDIMENSION\n5\n30\n8\ndims\n2\n*D2\n10\n0\n20\n0\n11\n1000\n21\n-600\n70\n102\n",
    "13\n1000\n23\n0\n14\n1000\n24\n-400\n42\n1000\n",
    "0\nINSERT\n5\n40\n8\nwalls\n2\nCOLUMN\n10\n5000\n20\n0\n",
    "0\nLINE\n5\n50\n8\nwalls\n10\n7000\n20\n0\n11\n7000\n21\n900\n",
    "0\nENDSEC\n0\nEOF\n",
);

struct Plan {
    document: DocumentStore,
    id: UnderlayId,
    read: UnderlayLines,
}

type Planned = Result<CommandBatch, UnderlayObjectError>;

impl Plan {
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
        (self.document.current().underlay(self.id).unwrap())
            .edits
            .clone()
    }

    fn lines(&self) -> UnderlayLines {
        let underlay = self.document.current().underlay(self.id).unwrap().clone();
        self.read.clone().edited(&underlay.edits, &underlay.layers)
    }

    fn object(&self, handle: u64) -> u32 {
        let found = (self.read.objects().objects.iter())
            .position(|object| object.parent.is_none() && object.handle == handle);
        u32::try_from(found.unwrap()).unwrap()
    }

    /// Makes the edit `plan` as one Undo step and returns the object last in the drawing.
    fn apply(
        &mut self,
        plan: impl FnOnce(&Snapshot, UnderlayId, &UnderlayLines) -> Planned,
    ) -> u32 {
        let steps = self.document.visible_undo_steps();
        let batch = plan(&self.document.current(), self.id, &self.lines()).unwrap();
        self.document.apply_batch(&batch).unwrap();
        assert_eq!(self.document.visible_undo_steps(), steps + 1);
        u32::try_from(self.lines().objects().objects.len() - 1).unwrap()
    }

    fn draw(&mut self, shape: DrawnShape) -> u32 {
        self.apply(|snapshot, id, _| plan_underlay_drawing(snapshot, id, "walls", vec![shape]))
    }

    fn polyline(&mut self, points_mm: &[[f64; 2]], closed: bool) -> u32 {
        let points_mm = points_mm.to_vec();
        self.draw(DrawnShape::Polyline { points_mm, closed })
    }

    fn dimension(&mut self, points: [[f64; 2]; 2], line: [f64; 2], angle: f64) -> u32 {
        let own = LinearDimension::new(points[0], points[1], line, angle, style());
        self.apply(|snapshot, id, _| plan_underlay_dimension(snapshot, id, "walls", own))
    }

    fn line_edit(&mut self, object: u32, edit: LineEdit) {
        self.apply(|snapshot, id, lines| {
            plan_underlay_line_edit(snapshot, id, lines, object, edit, &[])
        });
    }

    fn transform(&mut self, ids: &[u32], map: &Affine) {
        self.apply(|snapshot, id, lines| {
            let how = ObjectTransform::Move { known: &[] };
            plan_underlay_object_transform(snapshot, id, lines, ids, map, how)
        });
    }

    /// The points of dimensions lying on nothing: the object and which of its points.
    fn loose(&self) -> Vec<(u32, usize)> {
        (self.loose_ends().iter())
            .map(|end| (end.object, end.end))
            .collect()
    }

    fn loose_ends(&self) -> Vec<MeasuredEnd> {
        let snapshot = self.document.current();
        loose_ends(&self.shown(&snapshot))
    }

    fn shown<'a>(&self, snapshot: &'a Snapshot) -> Vec<ShownDrawing<'a>> {
        (snapshot.underlays())
            .map(|underlay| {
                let lines = (self.read.clone()).edited(&underlay.edits, &underlay.layers);
                ShownDrawing {
                    underlay,
                    tree: Arc::new(ObjectTree::new(&lines)),
                    lines: Arc::new(lines),
                    read: Arc::new(self.read.clone()),
                }
            })
            .collect()
    }

    fn remove(&mut self, ids: &[u32]) {
        self.apply(|snapshot, id, lines| plan_underlay_object_removal(snapshot, id, lines, ids));
    }

    fn now(&self, object: u32) -> ReadDimension {
        (self.lines().redrawn(&self.edits(), object, 1.0)).expect("a dimension")
    }

    fn linear(&self, object: u32) -> LinearDimension {
        match self.now(object) {
            ReadDimension::Linear(own) => own,
            other => panic!("{other:?}"),
        }
    }

    /// The numbers the linear dimensions `objects` show.
    fn texts<const N: usize>(&self, objects: [u32; N]) -> [String; N] {
        objects.map(|object| self.linear(object).text())
    }
}

/// The dimensions that stayed as the file has them in the edits since `before`, though what
/// they measure moved with the objects `moved`.
fn kept(plan: &Plan, before: &Snapshot, moved: &[u32]) -> Vec<u32> {
    let after = plan.document.current();
    let [before, after] = [plan.shown(before), plan.shown(&after)];
    let moved = moved.iter().copied().collect();
    (kept_as_read(&before[0], &after[0], &moved).into_iter()).collect()
}

fn style() -> DimensionStyle {
    DimensionStyle::for_scale(50.0)
}

const fn by(x: f64, y: f64) -> Affine {
    [[1.0, 0.0, x], [0.0, 1.0, y]]
}

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

const RECTANGLE: [[f64; 2]; 4] = [
    [0.0, 5000.0],
    [3000.0, 5000.0],
    [3000.0, 7000.0],
    [0.0, 7000.0],
];

/// A rectangle of 3000 by 2000 with the dimension of its lower side and of its left one.
fn rectangle(plan: &mut Plan) -> [u32; 3] {
    let [a, b, _, d] = RECTANGLE;
    let outline = plan.polyline(&RECTANGLE, true);
    let wide = plan.dimension([a, b], [0.0, 4500.0], 0.0);
    let high = plan.dimension([a, d], [-500.0, 5000.0], 90.0);
    [outline, wide, high]
}

#[test]
fn a_dragged_corner_takes_its_dimension_along_and_one_undo_brings_both_back() {
    let mut plan = Plan::new();
    let [outline, wide, high] = rectangle(&mut plan);
    let before = plan.linear(wide);
    let steps = plan.document.visible_undo_steps();
    plan.line_edit(
        outline,
        LineEdit::MoveCorner {
            corner_mm: RECTANGLE[1],
            to_mm: [3500.0, 5000.0],
        },
    );
    assert_eq!(plan.texts([wide, high]), ["3500", "2000"]);
    let after = plan.linear(wide);
    assert_eq!(after.second_mm, [3500.0, 5000.0]);
    assert_eq!(after.ends()[0], before.ends()[0], "its line stays");
    assert_eq!(plan.document.visible_undo_steps(), steps + 1);
    plan.document.undo().unwrap();
    assert_eq!(plan.linear(wide), before);
}

#[test]
fn a_dragged_side_takes_the_dimensions_across_it_and_leaves_the_one_beside_another() {
    let mut plan = Plan::new();
    let [outline, wide, high] = rectangle(&mut plan);
    // From the middle of the left side to the middle of the right one.
    let across = plan.dimension([[0.0, 6000.0], [3000.0, 6000.0]], [0.0, 7500.0], 0.0);
    let left = plan.linear(high);
    plan.line_edit(
        outline,
        LineEdit::MoveSide {
            side_mm: [3000.0, 6000.0],
            by_mm: [400.0, 0.0],
        },
    );
    assert_eq!(plan.texts([wide, across]), ["3400", "3400"]);
    assert_eq!(plan.linear(high), left);

    // The side a dimension lies along takes it whole, its line as far from it.
    plan.line_edit(
        outline,
        LineEdit::MoveSide {
            side_mm: [1700.0, 5000.0],
            by_mm: [0.0, -300.0],
        },
    );
    let moved = plan.linear(wide);
    assert_eq!(moved.text(), "3400");
    assert!(close(moved.first_mm, [0.0, 4700.0]));
    assert!((moved.ends()[0][1] - 4200.0).abs() < 1e-6, "{moved:?}");
    assert_eq!(plan.texts([high]), ["2300"]);
}

#[test]
fn a_longer_line_takes_the_dimension_of_its_end_and_not_that_of_a_place_inside() {
    let mut plan = Plan::new();
    let line = plan.object(0x10);
    let whole = plan.object(0x20);
    let window = plan.dimension([[0.0, 0.0], [600.0, 0.0]], [0.0, -400.0], 0.0);
    plan.line_edit(
        line,
        LineEdit::MoveEnd {
            end_mm: [1000.0, 0.0],
            to_mm: [1500.0, 0.0],
        },
    );
    assert_eq!(plan.texts([whole, window]), ["1500", "600"]);
    // On to the line standing at 7000.
    plan.line_edit(
        line,
        LineEdit::Extend {
            pick_mm: [1400.0, 0.0],
        },
    );
    let reach = plan.linear(whole).measurement();
    assert!(reach > 1500.0, "{reach}");
    assert_eq!(plan.texts([window]), ["600"]);
}

#[test]
fn a_line_trimmed_at_its_end_takes_the_dimension_and_one_cut_in_its_middle_does_not() {
    for by_tool in [false, true] {
        let mut plan = Plan::new();
        let whole = plan.object(0x20);
        plan.polyline(&[[800.0, -500.0], [800.0, 500.0]], false);
        let line = plan.object(0x10);
        let trim = |plan: &mut Plan, pick_mm: [f64; 2]| {
            if by_tool {
                plan.apply(|snapshot, id, lines| {
                    plan_trim(snapshot, id, lines, line, pick_mm, &BTreeSet::new())
                });
            } else {
                plan.line_edit(line, LineEdit::Trim { pick_mm });
            }
        };
        trim(&mut plan, [900.0, 0.0]);
        assert_eq!(plan.texts([whole]), ["800"], "by the tool: {by_tool}");
        plan.document.undo().unwrap();
        plan.polyline(&[[300.0, -500.0], [300.0, 500.0]], false);
        trim(&mut plan, [500.0, 0.0]);
        assert_eq!(plan.texts([whole]), ["1000"], "by the tool: {by_tool}");
    }
}

#[test]
fn an_aligned_dimension_stays_aligned_and_a_level_one_level() {
    let mut plan = Plan::new();
    let ends = [[0.0, 9000.0], [4000.0, 12_000.0]];
    let slope = plan.polyline(&ends, false);
    let angle = 3.0_f64.atan2(4.0).to_degrees();
    // 500 from the line.
    let aligned = plan.dimension(ends, [-300.0, 9400.0], angle);
    let level = plan.dimension(ends, [0.0, 8000.0], 0.0);
    assert_eq!(plan.texts([aligned, level]), ["5000", "4000"]);
    plan.line_edit(
        slope,
        LineEdit::MoveEnd {
            end_mm: ends[1],
            to_mm: [5000.0, 21_000.0],
        },
    );
    assert_eq!(plan.texts([aligned, level]), ["13000", "5000"]);
    let now = plan.linear(aligned);
    let [x, y] = now.ends()[0];
    assert!((x.hypot(y - 9000.0) - 500.0).abs() < 1e-6, "{now:?}");
    assert_eq!(plan.linear(level).angle_deg, 0.0);
}

#[test]
fn a_moved_outline_takes_its_dimensions_whole_once_and_a_copy_none() {
    let mut plan = Plan::new();
    let [outline, wide, high] = rectangle(&mut plan);
    let was = [wide, high].map(|id| plan.linear(id));
    let map = by(700.0, -300.0);
    // A quarter turn about the origin.
    let turn = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0]];
    for map in [map, turn] {
        for ids in [vec![outline], vec![outline, wide]] {
            plan.transform(&ids, &map);
            let now = [wide, high].map(|id| plan.linear(id));
            for (now, was) in now.iter().zip(&was) {
                let wanted = was.transformed(&map);
                assert!(close(now.first_mm, wanted.first_mm), "{now:?}");
                assert!(close(now.second_mm, wanted.second_mm), "{now:?}");
                assert!(close(now.ends()[0], wanted.ends()[0]), "{now:?}");
                assert_eq!(now.text(), was.text());
            }
            plan.document.undo().unwrap();
        }
    }
    let read = plan.read.clone();
    plan.apply(|snapshot, id, lines| {
        let how = ObjectTransform::Copy { read: &read };
        plan_underlay_object_transform(snapshot, id, lines, &[outline], &map, how)
    });
    assert_eq!([wide, high].map(|id| plan.linear(id)), was);
}

#[test]
fn a_scaled_outline_changes_the_number_and_not_the_size_of_the_text() {
    let mut plan = Plan::new();
    let [outline, wide, _] = rectangle(&mut plan);
    let circle = plan.draw(DrawnShape::Circle {
        center_mm: [9000.0, 9000.0],
        radius_mm: 500.0,
    });
    let radius = RadialDimension::new(
        RadialKind::Radius,
        [9000.0, 9000.0],
        [9500.0, 9000.0],
        [9900.0, 9000.0],
        style(),
    );
    let radius =
        plan.apply(|snapshot, id, _| plan_underlay_radial_dimension(snapshot, id, "walls", radius));
    let height = plan.linear(wide).style.text_height_mm;
    plan.transform(&[outline, circle], &[[2.0, 0.0, 0.0], [0.0, 2.0, 0.0]]);
    let now = plan.linear(wide);
    assert_eq!(now.text(), "6000");
    assert_eq!(now.style.text_height_mm, height);
    // 500 below the side, as before.
    assert!((now.ends()[0][1] - 9500.0).abs() < 1e-6, "{now:?}");
    let ReadDimension::Radial(radius) = plan.now(radius) else {
        panic!("a radius")
    };
    assert_eq!(radius.text(), "R1000");
    assert!(close(radius.center_mm, [18_000.0, 18_000.0]));
    assert_eq!(radius.style.text_height_mm, height);
}

#[test]
fn an_angle_stays_that_of_its_two_lines() {
    let mut plan = Plan::new();
    let origin = [20_000.0, 0.0];
    let floor = [origin, [24_000.0, 0.0]];
    let wall = [origin, [20_000.0, 3000.0]];
    let lines = [floor, wall].map(|ends| plan.polyline(&ends, false));
    let own = AngularDimension::of_lines(floor, wall, [21_000.0, 1000.0], style()).unwrap();
    assert_eq!([own.first_mm, own.second_mm], [floor[1], wall[1]]);
    let radius = own.radius();
    let angle =
        plan.apply(|snapshot, id, _| plan_underlay_angular_dimension(snapshot, id, "walls", own));
    let now = |plan: &Plan| match plan.now(angle) {
        ReadDimension::Angular(own) => own,
        other => panic!("{other:?}"),
    };
    // The wall leans out over the floor: 45 degrees less.
    plan.line_edit(
        lines[1],
        LineEdit::MoveEnd {
            end_mm: wall[1],
            to_mm: [23_000.0, 3000.0],
        },
    );
    assert_eq!(now(&plan).text(), "45°");
    assert!((now(&plan).radius() - radius).abs() < 1e-6);
    // Moved away along the floor it still measures from where the two lines cross.
    plan.transform(&[lines[1]], &by(500.0, 0.0));
    assert_eq!(now(&plan).text(), "45°");
    assert!(
        close(now(&plan).vertex_mm, [20_500.0, 0.0]),
        "{:?}",
        now(&plan)
    );
    // Both together take it whole.
    plan.transform(&lines, &by(0.0, 800.0));
    assert!(close(now(&plan).vertex_mm, [20_500.0, 800.0]));
    assert_eq!(now(&plan).text(), "45°");
}

#[test]
fn a_level_and_the_tip_of_a_note_go_with_their_lines() {
    let mut plan = Plan::new();
    let floor = plan.polyline(&[[30_000.0, 0.0], [34_000.0, 0.0]], false);
    let ceiling = plan.polyline(&[[30_000.0, 2600.0], [34_000.0, 2600.0]], false);
    let mark = ElevationMark::beside([31_000.0, 2600.0], [30_000.0, 0.0], 0.0, style());
    let mark =
        plan.apply(|snapshot, id, _| plan_underlay_elevation_mark(snapshot, id, "walls", mark));
    let bend = [33_000.0, 4000.0];
    let note = Leader::new(vec![[32_000.0, 2600.0], bend], "plaster", 125.0, 125.0);
    let note = plan.apply(|snapshot, id, _| plan_underlay_leader(snapshot, id, "walls", note));
    let level = |plan: &Plan| match plan.now(mark) {
        ReadDimension::Elevation(own) => own.text(),
        other => panic!("{other:?}"),
    };
    assert_eq!(level(&plan), "+2,600");
    let (lines, before) = (plan.lines(), plan.edits());
    plan.transform(&[ceiling], &by(0.0, 150.0));
    assert_eq!(level(&plan), "+2,750");
    let went = followed_dimensions(&lines, &before, &plan.edits(), &BTreeSet::from([ceiling]));
    assert_eq!([went.dimensions, went.leaders], [1, 1]);
    let ReadDimension::Leader(moved) = plan.now(note) else {
        panic!("a leader")
    };
    assert_eq!(moved.points_mm, [[32_000.0, 2750.0], bend]);
    // The datum lies on the floor.
    plan.transform(&[floor], &by(0.0, 50.0));
    assert_eq!(level(&plan), "+2,700");
}

#[test]
fn a_block_takes_the_dimension_of_its_corner_and_a_hidden_layer_does_not_matter() {
    let mut plan = Plan::new();
    let (column, line) = (plan.object(0x40), plan.object(0x10));
    let gap = plan.dimension([[1000.0, 0.0], [5000.0, 0.0]], [0.0, -900.0], 0.0);
    plan.transform(&[column], &by(250.0, 0.0));
    assert_eq!(plan.texts([gap]), ["4250"]);
    plan.transform(&[line], &by(-100.0, 0.0));
    assert_eq!(plan.texts([gap]), ["4350"]);
}

#[test]
fn a_text_that_would_be_untrue_goes_and_one_around_the_value_stays() {
    for (text, shown) in [("3000 clear", "3500"), ("<> clear", "3500 clear")] {
        let mut plan = Plan::new();
        let outline = plan.polyline(&RECTANGLE, true);
        let mut own = LinearDimension::new(RECTANGLE[0], RECTANGLE[1], [0.0, 4500.0], 0.0, style());
        own.text_override = text.to_owned();
        let wide =
            plan.apply(|snapshot, id, _| plan_underlay_dimension(snapshot, id, "walls", own));
        plan.line_edit(
            outline,
            LineEdit::MoveCorner {
                corner_mm: RECTANGLE[1],
                to_mm: [3500.0, 5000.0],
            },
        );
        assert_eq!(plan.texts([wide]), [shown]);
    }
}

#[test]
fn a_dimension_that_would_measure_nothing_stays_as_it_was() {
    let mut plan = Plan::new();
    let line = plan.polyline(&[[0.0, 9000.0], [1000.0, 9000.0]], false);
    let high = plan.dimension([[1000.0, 9000.0], [1000.0, 8000.0]], [1500.0, 0.0], 90.0);
    let was = plan.linear(high);
    plan.line_edit(
        line,
        LineEdit::MoveEnd {
            end_mm: [1000.0, 9000.0],
            to_mm: [1000.0, 8000.0],
        },
    );
    assert_eq!(plan.linear(high), was);
}

#[test]
fn a_dimension_of_the_file_follows_into_the_written_dxf_and_one_kept_as_read_stays() {
    let mut plan = Plan::new();
    let [line, read, ordinate] = [0x10, 0x20, 0x30].map(|handle| plan.object(handle));
    assert!(plan.lines().redrawn(&plan.edits(), ordinate, 1.0).is_none());
    let whole = plan.document.current();
    let (lines, before) = (plan.lines(), plan.edits());
    plan.line_edit(
        line,
        LineEdit::MoveEnd {
            end_mm: [1000.0, 0.0],
            to_mm: [1200.0, 0.0],
        },
    );
    let followed = |except: &[u32]| {
        let except = except.iter().copied().collect();
        followed_dimensions(&lines, &before, &plan.edits(), &except).dimensions
    };
    assert_eq!([followed(&[line]), followed(&[line, read])], [1, 0]);
    // The ordinate measured the end that went, though the line still runs there.
    assert_eq!(kept(&plan, &whole, &[line]), [ordinate]);

    let options = DxfImportOptions::new(None);
    let written = write_edited_dxf(DRAWING.as_bytes(), options, &plan.read, &plan.edits()).unwrap();
    let again = read_dxf_underlay(&written.dxf, options).unwrap();
    let mut measured = (again.lines.objects().objects.iter())
        .filter(|object| object.parent.is_none())
        .filter_map(|object| match &object.detail {
            ObjectDetail::Dimension {
                measurement,
                points_mm,
                ..
            } => {
                let at = |code| points_mm.iter().find(|(own, _)| *own == code).unwrap().1;
                Some((measurement.unwrap().round(), at(13), at(14)))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    measured.sort_by(|a, b| b.0.total_cmp(&a.0));
    assert_eq!(
        measured,
        [
            (1200.0, [0.0, 0.0], [1200.0, 0.0]),
            (1000.0, [1000.0, 0.0], [1000.0, -400.0]),
        ]
    );
}

#[test]
fn a_dimension_whose_line_is_gone_is_loose_until_it_measures_something_again() {
    let mut plan = Plan::new();
    let [outline, wide, high] = rectangle(&mut plan);
    let beside = plan.polyline(&[[3000.0, 5000.0], [3000.0, 4000.0]], false);
    assert_eq!(plan.loose(), []);
    let before = plan.document.current();
    plan.remove(&[outline]);
    // The line beside still has an end in the second point of the lower one.
    assert_eq!(plan.loose(), [(wide, 0), (high, 0), (high, 1)]);
    let ends = plan.loose_ends();
    assert_eq!(newly_loose(&[], &ends, &plan.shown(&before)).len(), 3);
    assert!(newly_loose(&ends, &ends, &plan.shown(&before)).is_empty());
    // One moved away by hand is loose, and not by an edit of what it measures.
    let before = plan.document.current();
    let was = plan.loose_ends();
    plan.transform(&[wide], &by(0.0, 77.0));
    let ends = plan.loose_ends();
    assert_eq!(plan.loose(), [(wide, 0), (wide, 1), (high, 0), (high, 1)]);
    assert!(newly_loose(&was, &ends, &plan.shown(&before)).is_empty());
    plan.document.undo().unwrap();
    plan.document.undo().unwrap();
    assert_eq!(plan.loose(), []);
    plan.remove(&[beside]);
    assert_eq!(plan.loose(), []);
}

#[test]
fn a_point_on_a_line_a_circle_or_its_centre_measures_something_and_one_in_a_text_nothing() {
    let mut plan = Plan::new();
    plan.draw(DrawnShape::Circle {
        center_mm: [9000.0, 9000.0],
        radius_mm: 500.0,
    });
    // Where no corner of the chords the circle is drawn by lies.
    let rim = [1.234_f64.cos(), 1.234_f64.sin()].map(|way| 9000.0 + 500.0 * way);
    plan.dimension([[333.0, 0.0], rim], [0.0, 12_000.0], 0.0);
    plan.dimension([[9000.0, 9000.0], [5200.0, 150.0]], [0.0, 12_000.0], 0.0);
    assert_eq!(plan.loose(), []);
    plan.draw(DrawnShape::Text {
        anchor_mm: [2000.0, 2000.0],
        height_mm: 125.0,
        rotation_deg: 0.0,
        text: "hall".to_owned(),
    });
    let lost = plan.dimension([[333.0, 0.0], [2000.0, 2000.0]], [0.0, 3000.0], 0.0);
    // A dimension measures no other one's line.
    let other = plan.dimension([[0.0, 0.0], [400.0, 3000.0]], [0.0, 3500.0], 0.0);
    assert_eq!(plan.loose(), [(lost, 1), (other, 1)]);
}

#[test]
fn a_dimension_of_the_file_is_loose_only_once_what_it_measured_is_gone() {
    let mut plan = Plan::new();
    let [line, read, ordinate, column] = [0x10, 0x20, 0x30, 0x40].map(|own| plan.object(own));
    // The ordinate counts from the origin, where the line begins.
    plan.transform(&[column], &by(10.0, 0.0));
    assert_eq!(plan.loose(), []);
    plan.remove(&[line]);
    assert_eq!(
        plan.loose(),
        [(read, 0), (read, 1), (ordinate, 0), (ordinate, 1)]
    );
}

#[test]
fn a_turned_end_of_an_arc_takes_the_dimension_of_that_end() {
    let mut plan = Plan::new();
    let arc = plan.draw(DrawnShape::Arc {
        center_mm: [9000.0, 9000.0],
        radius_mm: 500.0,
        start_deg: 0.0,
        end_deg: 90.0,
    });
    let wide = plan.dimension([[9500.0, 9000.0], [9000.0, 9500.0]], [0.0, 9900.0], 0.0);
    plan.line_edit(
        arc,
        LineEdit::MoveEnd {
            end_mm: [9000.0, 9500.0],
            to_mm: [8000.0, 9000.0],
        },
    );
    let now = plan.linear(wide);
    assert_eq!(now.text(), "1000");
    assert!(close(now.second_mm, [8500.0, 9000.0]), "{now:?}");
}

/// Draws the angle between `lines`, its arc through `arc`, with their ends as its arms.
fn angle_of(plan: &mut Plan, [first, second]: [[[f64; 2]; 2]; 2], arc: [f64; 2]) -> u32 {
    let own = AngularDimension::of_lines(first, second, arc, style()).unwrap();
    plan.apply(|snapshot, id, _| plan_underlay_angular_dimension(snapshot, id, "walls", own))
}

fn angular(plan: &Plan, object: u32) -> AngularDimension {
    match plan.now(object) {
        ReadDimension::Angular(own) => own,
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_angle_stays_while_its_two_lines_do() {
    let mut plan = Plan::new();
    let [top, left, right] = [[0.0, 23_000.0], [-3000.0, 20_000.0], [3000.0, 20_000.0]];
    let rafters = [[top, left], [top, right]];
    for rafter in rafters {
        plan.polyline(&rafter, false);
    }
    let beam = plan.polyline(&[left, right], false);
    let post = plan.polyline(
        &[top, [100.0, 23_000.0], [100.0, 25_000.0], [0.0, 25_000.0]],
        true,
    );
    let angle = angle_of(&mut plan, rafters, [0.0, 22_000.0]);
    let was = angular(&plan, angle);
    assert_eq!(was.text(), "90°");
    plan.transform(&[beam], &by(0.0, -500.0));
    assert_eq!(angular(&plan, angle), was);
    let end_mm = [3000.0, 19_500.0];
    let to_mm = [3000.0, 18_000.0];
    plan.line_edit(beam, LineEdit::MoveEnd { end_mm, to_mm });
    assert_eq!(angular(&plan, angle), was);
    plan.transform(&[post], &by(700.0, 0.0));
    assert_eq!(angular(&plan, angle), was);
    // Leaning on one rafter, with a side along it.
    let shelf = plan.polyline(&[top, left, [-3000.0, 20_100.0]], true);
    plan.transform(&[shelf], &by(0.0, -900.0));
    assert_eq!(angular(&plan, angle), was);
}

#[test]
fn an_angle_stays_less_than_half_a_turn_where_its_lines_pass_over_each_other() {
    let mut plan = Plan::new();
    let origin = [20_000.0, 0.0];
    let floor = [origin, [24_000.0, 0.0]];
    let ramp = [origin, [24_000.0, 350.0]];
    plan.polyline(&floor, false);
    let line = plan.polyline(&ramp, false);
    let angle = angle_of(&mut plan, [floor, ramp], [23_000.0, 100.0]);
    let radius = angular(&plan, angle).radius();
    assert_eq!(angular(&plan, angle).text(), "5°");
    let (end_mm, to_mm) = (ramp[1], [24_000.0, -350.0]);
    plan.line_edit(line, LineEdit::MoveEnd { end_mm, to_mm });
    assert_eq!(angular(&plan, angle).text(), "5°");
    assert!(angular(&plan, angle).arc_mm[1] < 0.0);
    assert!((angular(&plan, angle).radius() - radius).abs() < 1e-6);
}

/// The dimension 0x20 and the line it measures copied by `map`, those copies.
fn copied(plan: &mut Plan, map: Affine) -> [u32; 2] {
    let (line, read) = (plan.object(0x10), plan.object(0x20));
    let first = u32::try_from(plan.lines().objects().objects.len()).unwrap();
    let source = plan.read.clone();
    plan.apply(|snapshot, id, lines| {
        let how = ObjectTransform::Copy { read: &source };
        plan_underlay_object_transform(snapshot, id, lines, &[line, read], &map, how)
    });
    [first, first + 1]
}

#[test]
fn a_copied_dimension_of_the_file_goes_along_with_the_copied_line() {
    let mut plan = Plan::new();
    let [line, copy] = copied(&mut plan, by(0.0, 9000.0));
    // One drawn after it keeps its place in the list of objects.
    let after = plan.polyline(&[[0.0, 15_000.0], [10.0, 15_000.0]], false);
    assert_eq!(plan.texts([copy]), ["1000"]);
    plan.line_edit(
        line,
        LineEdit::MoveEnd {
            end_mm: [1000.0, 9000.0],
            to_mm: [1500.0, 9000.0],
        },
    );
    let lines = plan.lines();
    let shown = (lines.objects().objects.iter().zip(0_u32..))
        .filter(|(object, _)| object.parent.is_none() && !object.removed)
        .filter(|(object, _)| matches!(object.detail, ObjectDetail::Dimension { .. }))
        .map(|(_, id)| id)
        .collect::<Vec<_>>();
    let [read, _, anew] = shown[..] else {
        panic!("{shown:?}")
    };
    assert_eq!(plan.texts([read, anew]), ["1000", "1500"]);
    assert!(close(plan.linear(anew).ends()[0], [0.0, 9300.0]));
    let still = &lines.objects().objects[usize::try_from(after).unwrap()];
    assert!(!still.removed && still.added_by.is_some());
    assert_eq!(plan.loose(), []);
    plan.document.undo().unwrap();
    assert_eq!(plan.texts([copy]), ["1000"]);
}

#[test]
fn a_copied_dimension_of_the_file_whose_line_is_gone_is_loose() {
    let mut plan = Plan::new();
    let [line, copy] = copied(&mut plan, by(0.0, 9000.0));
    assert_eq!(plan.loose(), []);
    let before = plan.document.current();
    plan.remove(&[line]);
    assert_eq!(plan.loose(), [(copy, 0), (copy, 1)]);
    let ends = plan.loose_ends();
    assert_eq!(newly_loose(&[], &ends, &plan.shown(&before)).len(), 2);
}

#[test]
fn a_text_given_stays_while_the_length_does_however_long_it_is() {
    let ends = [[3990.0, 4029.0], [6570.0, 12_471.0]];
    let angle = 8442.0_f64.atan2(2580.0).to_degrees();
    let turn = |degrees: f64| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        [[cos, -sin, 2000.0], [sin, cos, -700.0]]
    };
    let maps = [
        by(2251.0, 203.0),
        turn(15.0),
        turn(30.0),
        turn(45.0),
        turn(60.0),
    ];
    for map in maps {
        let mut plan = Plan::new();
        let slope = plan.polyline(&ends, false);
        let mut own = LinearDimension::new(ends[0], ends[1], [3700.0, 4100.0], angle, style());
        own.text_override = "8830 clear".to_owned();
        let dimension =
            plan.apply(|snapshot, id, _| plan_underlay_dimension(snapshot, id, "walls", own));
        plan.transform(&[slope], &map);
        assert_eq!(plan.texts([dimension]), ["8830 clear"], "{map:?}");
        assert!(close(plan.linear(dimension).first_mm, {
            let [x, y] = ends[0];
            map.map(|[a, b, c]| a * x + b * y + c)
        }));
    }
}

#[test]
fn a_place_past_the_ends_of_an_arc_is_none_of_its() {
    let mut plan = Plan::new();
    // The swing of a door, and the pier as wide on the other side of its hinge.
    let hinge = [9000.0, 9000.0];
    let swing = plan.draw(DrawnShape::Arc {
        center_mm: hinge,
        radius_mm: 900.0,
        start_deg: 0.0,
        end_deg: 90.0,
    });
    let pier = [[8100.0, 9000.0], [8100.0, 8000.0]];
    let pier = (plan.polyline(&pier, false), pier[0]);
    let wide = plan.dimension([[0.0, 9000.0], pier.1], [0.0, 9900.0], 0.0);
    let was = plan.linear(wide);
    plan.transform(&[swing], &by(100.0, 0.0));
    assert_eq!(plan.linear(wide), was);
    plan.document.undo().unwrap();
    // A radius of the arc may stand there.
    let radius = RadialDimension::new(RadialKind::Radius, hinge, pier.1, pier.1, style());
    let radius =
        plan.apply(|snapshot, id, _| plan_underlay_radial_dimension(snapshot, id, "walls", radius));
    plan.remove(&[pier.0]);
    assert_eq!(plan.loose(), [(wide, 0), (wide, 1)]);
    plan.transform(&[swing], &by(100.0, 0.0));
    let ReadDimension::Radial(radius) = plan.now(radius) else {
        panic!("a radius")
    };
    assert!(close(radius.center_mm, [9100.0, 9000.0]), "{radius:?}");
    assert_eq!(plan.linear(wide), was);
}

#[test]
fn furniture_moved_off_a_wall_leaves_the_dimensions_of_the_wall() {
    let mut plan = Plan::new();
    let [outline, wide, high] = rectangle(&mut plan);
    let [a, _, _, d] = RECTANGLE;
    let wardrobe = [a, [600.0, 5000.0], [600.0, 5500.0], [0.0, 5500.0]];
    let wardrobe = plan.polyline(&wardrobe, true);
    let sill = ElevationMark::beside([4000.0, 5000.0], a, 0.0, style());
    let level =
        plan.apply(|snapshot, id, _| plan_underlay_elevation_mark(snapshot, id, "walls", sill));
    // From the wall to the wardrobe it goes with that.
    let gap = plan.dimension([[600.0, 5000.0], RECTANGLE[1]], [0.0, 4000.0], 0.0);
    let was = [wide, high].map(|id| plan.linear(id));
    let mark = plan.now(level);
    plan.transform(&[wardrobe], &by(300.0, 200.0));
    assert_eq!([wide, high].map(|id| plan.linear(id)), was);
    assert_eq!(plan.now(level), mark);
    assert_eq!(plan.texts([gap]), ["2100"]);
    plan.line_edit(
        outline,
        LineEdit::MoveCorner {
            corner_mm: d,
            to_mm: [0.0, 7500.0],
        },
    );
    assert_eq!(plan.texts([wide, high]), ["3000", "2500"]);
}

#[test]
fn a_dimension_kept_as_read_is_named_only_when_what_it_measures_goes() {
    let mut plan = Plan::new();
    let [line, ordinate, column] = [0x10, 0x30, 0x40].map(|own| plan.object(own));
    let next = plan.polyline(&[[1000.0, 0.0], [1000.0, -700.0]], false);
    let before = plan.document.current();
    plan.transform(&[column], &by(10.0, 0.0));
    assert!(kept(&plan, &before, &[column]).is_empty());
    // Longer at its other end the line still ends where the ordinate measures.
    let before = plan.document.current();
    plan.line_edit(
        line,
        LineEdit::MoveEnd {
            end_mm: [0.0, 0.0],
            to_mm: [-300.0, 0.0],
        },
    );
    assert_eq!(kept(&plan, &before, &[line]), [ordinate], "its origin");
    let before = plan.document.current();
    plan.transform(&[next], &by(50.0, 0.0));
    // The line that stays runs from the origin to the place.
    assert!(kept(&plan, &before, &[next]).is_empty());
}
