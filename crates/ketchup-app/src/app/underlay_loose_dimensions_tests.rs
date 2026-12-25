//! Dimensions of a drawing in a headless window: they go along with the corner they measure,
//! and one whose lines are gone is ringed and says so until it measures something again
//! (R1223og-AN-G1).
use super::underlay_edit::FindRegions;
use super::underlay_grips_tests::drag;
use super::underlay_snapping_tests::{
    imported_alone_with, imported_beside, imported_dxf_into, imported_with,
};
use super::underlay_transform_tests::{click, point, press, shell_of};
use crate::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::dimension::{
    DimensionStyle, LinearDimension, plan_underlay_dimension,
};
use ketchup_model::underlay::drawn::DrawnShape;

const RECTANGLE: [[f64; 2]; 4] = [
    [270.0, 160.0],
    [350.0, 160.0],
    [350.0, 230.0],
    [270.0, 230.0],
];

fn drawing(app: &KetchupApp) -> UnderlayId {
    app.document.current().underlays().next().unwrap().id
}

/// The object of the drawing drawn last.
fn last(app: &KetchupApp) -> u32 {
    app.underlay_object_count(drawing(app)) - 1
}

/// The plan with a rectangle and the dimension of its lower side, and the ids of both.
fn dimensioned(mut app: KetchupApp) -> (KetchupApp, [u32; 2]) {
    let underlay = drawing(&app);
    let rectangle = DrawnShape::Polyline {
        points_mm: RECTANGLE.to_vec(),
        closed: true,
    };
    app.draw_into_underlay(underlay, "axes", vec![rectangle], FindRegions::Here)
        .unwrap();
    let outline = last(&app);
    let style = DimensionStyle::for_scale(1.0);
    let wide = LinearDimension::new(RECTANGLE[0], RECTANGLE[1], [270.0, 130.0], 0.0, style);
    app.edit_underlay_drawing(underlay, FindRegions::Here, |snapshot, _| {
        plan_underlay_dimension(snapshot, underlay, "axes", wide)
    })
    .unwrap();
    let wide = last(&app);
    (app, [outline, wide])
}

fn text_of(app: &KetchupApp, object: u32) -> String {
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let lines = app.cached_underlay_lines(underlay).unwrap();
    (lines.linear_dimension(&underlay.edits, object).unwrap()).text()
}

/// The rings painted around loose ends.
fn rings(app: &KetchupApp) -> usize {
    let context = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 1000.0));
    let output = context.run(egui::RawInput::default(), |context| {
        let painter = context.layer_painter(egui::LayerId::background());
        app.paint_loose_dimension_ends(&painter, rect);
    });
    (output.shapes.iter())
        .filter(|clipped| {
            matches!(&clipped.shape, egui::Shape::Circle(circle)
                if circle.stroke.color == app.palette().warning)
        })
        .count()
}

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

fn at([x, y]: [f64; 2]) -> Vec3 {
    Vec3::new(x, y, 0.0)
}

#[test]
fn a_dragged_corner_takes_its_dimension_and_says_so() {
    let (app, [outline, wide]) = dimensioned(imported_alone_with(""));
    let mut harness = shell_of(app);
    settle(&mut harness);
    click(&mut harness, at([310.0, 230.0]));
    settle(&mut harness);
    let undo = harness.state().undo_step_count();
    // Onto the end of the upper axis.
    drag(&mut harness, at(RECTANGLE[0]), at([240.0, 120.0]));
    let app = harness.state();
    assert_eq!(text_of(app, wide), "110", "{}", app.digest);
    assert!(
        app.digest.ends_with(". 1 dimension went along"),
        "{}",
        app.digest
    );
    assert_eq!(app.undo_step_count(), undo + 1);
    assert_eq!(app.selection.underlay_objects(), &BTreeSet::from([outline]));
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.step();
    assert_eq!(text_of(harness.state(), wide), "80");

    // A grip taken up by a click and put back by Esc changes nothing.
    settle(&mut harness);
    click(&mut harness, at(RECTANGLE[0]));
    point(&mut harness, at([240.0, 120.0]));
    press(&mut harness, egui::Key::Escape);
    let app = harness.state();
    assert_eq!(text_of(app, wide), "80");
    assert_eq!(app.undo_step_count(), undo);
}

#[test]
fn a_dimension_whose_lines_are_gone_is_ringed_and_says_so_until_it_measures_again() {
    let (app, [outline, wide]) = dimensioned(imported_alone_with(""));
    let underlay = drawing(&app);
    let mut harness = shell_of(app);
    settle(&mut harness);
    assert_eq!(rings(harness.state()), 0);
    let app = harness.state_mut();
    app.pick_underlay_objects(underlay, &[outline], false);
    press(&mut harness, egui::Key::Delete);
    let app = harness.state_mut();
    assert!(
        app.digest
            .ends_with(". What 1 dimension measured is gone: a ring marks where"),
        "{}",
        app.digest
    );
    assert_eq!(rings(app), 2);
    app.pick_underlay_objects(underlay, &[wide], false);
    harness.step();
    harness.get_by_label_contains("Both its points lie on nothing");

    // Its first point dragged onto the end of the upper axis measures something again.
    drag(&mut harness, at(RECTANGLE[0]), at([240.0, 120.0]));
    assert_eq!(rings(harness.state()), 1, "{}", harness.state().digest);
    assert!(
        !harness.state().digest.contains("is gone"),
        "{}",
        harness.state().digest
    );
    harness.get_by_label_contains("Its second point lies on nothing");

    let app = harness.state_mut();
    app.dispatch_command(AppCommand::Undo);
    app.dispatch_command(AppCommand::Undo);
    assert_eq!(rings(app), 0);
}

#[test]
fn a_point_on_a_line_of_another_drawing_or_over_a_part_measures_something() {
    // The second drawing has a line up to the lower left corner of the rectangle.
    let beside = "0\nLINE\n8\naxes\n10\n270\n20\n160\n11\n270\n21\n-100\n";
    for (app, loose) in [
        (imported_alone_with(""), 2),
        (imported_beside(imported_alone_with(""), beside), 1),
    ] {
        let (mut app, [outline, _]) = dimensioned(app);
        let underlay = drawing(&app);
        let edited =
            (app.remove_underlay_objects(underlay, &[outline], FindRegions::Here)).unwrap();
        assert_eq!(edited.dimensions_loose, 1);
        assert_eq!(rings(&app), loose);
    }

    let mut app = imported_with("");
    let underlay = drawing(&app);
    let (low, size) = app.shown_part_bounds(&app.document.current())[0];
    let inside = [low.x + size.x / 3.0, low.y + size.y / 3.0];
    let outside = [low.x - 777.0, low.y - 777.0];
    let own = LinearDimension::new(
        inside,
        outside,
        outside,
        0.0,
        DimensionStyle::for_scale(1.0),
    );
    app.edit_underlay_drawing(underlay, FindRegions::Here, |snapshot, _| {
        plan_underlay_dimension(snapshot, underlay, "axes", own)
    })
    .unwrap();
    let loose = app.loose_dimension_ends();
    assert_eq!(loose.iter().map(|end| end.end).collect::<Vec<_>>(), [1]);
}

#[test]
fn a_hidden_layer_holds_a_dimension_and_shows_no_ring_of_its_own() {
    let (mut app, [outline, _]) = dimensioned(imported_alone_with(""));
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let axes = (underlay.layers.iter())
        .find(|layer| layer.name == "axes")
        .unwrap();
    let (underlay, tag) = (underlay.id, axes.tag);
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetTagVisibility {
                id: tag,
                visible: false,
            },
        ]))
        .unwrap();
    assert!(app.loose_dimension_ends().is_empty());
    app.remove_underlay_objects(underlay, &[outline], FindRegions::Here)
        .unwrap();
    assert_eq!(app.loose_dimension_ends().len(), 2);
    assert_eq!(rings(&app), 0);
}

/// A line of 100 with a dimension of the file 30 above it, its block drawing the number, and
/// a post beside them.
const DIMENSIONED_DXF: &str = concat!(
    "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
    "0\nSECTION\n2\nBLOCKS\n",
    "0\nBLOCK\n8\n0\n2\n*D1\n70\n1\n10\n0\n20\n0\n3\n*D1\n",
    "0\nLINE\n8\naxes\n10\n40\n20\n50\n11\n140\n21\n50\n",
    "0\nTEXT\n8\naxes\n10\n80\n20\n53\n40\n5\n1\n100\n0\nENDBLK\n8\n0\n0\nENDSEC\n",
    "0\nSECTION\n2\nENTITIES\n",
    "0\nLINE\n8\naxes\n10\n40\n20\n20\n11\n140\n21\n20\n",
    "0\nDIMENSION\n8\naxes\n2\n*D1\n10\n40\n20\n50\n11\n90\n21\n55\n70\n32\n",
    "13\n40\n23\n20\n14\n140\n24\n20\n42\n100\n",
    "0\nLINE\n8\naxes\n10\n200\n20\n0\n11\n200\n21\n120\n",
    "0\nENDSEC\n0\nEOF\n",
);

#[test]
fn a_copied_dimension_of_the_file_goes_along_and_stays_picked_when_drawn_anew() {
    let app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false);
    let mut app = imported_dxf_into(app, DIMENSIONED_DXF);
    let underlay = drawing(&app);
    let up = [[1.0, 0.0, 0.0], [0.0, 1.0, 100.0]];
    let count = app.underlay_object_count(underlay);
    let read = (0..count)
        .filter(|id| {
            let snapshot = app.document.current();
            let lines = app.cached_underlay_lines(snapshot.underlay(underlay).unwrap());
            let at = usize::try_from(*id).unwrap();
            lines.unwrap().objects().objects[at].parent.is_none()
        })
        .collect::<Vec<_>>();
    let [line, dimension, _] = read[..] else {
        panic!("{read:?}")
    };
    let pair = [line, dimension];
    app.pick_underlay_objects(underlay, &pair, false);
    assert!(app.commit_underlay_objects_map(underlay, &pair, Some(up), Some(None)));
    let [line_copy, copy] = [count, count + 1];
    assert_eq!(text_of(&app, copy), "100");
    let mut harness = shell_of(app);
    settle(&mut harness);
    (harness.state_mut()).pick_underlay_objects(underlay, &[line_copy], false);
    drag(&mut harness, at([140.0, 120.0]), at([200.0, 120.0]));
    let app = harness.state();
    assert!(
        app.digest.ends_with(". 1 dimension went along"),
        "{}",
        app.digest
    );
    let anew = last(app);
    assert!(!app.has_underlay_object(underlay, copy));
    assert_eq!([dimension, anew].map(|id| text_of(app, id)), ["100", "160"]);
    let app = harness.state_mut();
    app.dispatch_command(AppCommand::Undo);
    assert_eq!(text_of(app, copy), "100");

    // Its own grip draws it anew too, and it stays picked.
    app.pick_underlay_objects(underlay, &[copy], false);
    drag(&mut harness, at([140.0, 120.0]), at([200.0, 120.0]));
    let app = harness.state();
    assert_eq!(
        app.selection.underlay_objects(),
        &BTreeSet::from([last(app)])
    );
    assert_eq!(text_of(app, last(app)), "160", "{}", app.digest);
    assert!(app.has_underlay_object(underlay, line));
}
