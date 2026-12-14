//! The Hatch tool in a headless window (Peťo 2026-12-08, bod 11): a click inside a closed
//! rectangle of the drawing hatches it on the layer drawn into, in ANSI31 until a Hatch card
//! applied another pattern, one Undo step; a click outside any closed area draws nothing.
use super::underlay_hatch_card::HatchStyle;
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, shell_of};
use crate::*;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ketchup_model::underlay::drawn::{AddedObject, DrawnShape};

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

/// A closed rectangle 300 × 200 on layer `walls`.
const ROOM: &str = concat!(
    "0\nLWPOLYLINE\n8\nwalls\n90\n4\n70\n1\n",
    "10\n400\n20\n0\n10\n700\n20\n0\n10\n700\n20\n200\n10\n400\n20\n200\n",
);

/// The hatches drawn into the drawing: their layer and rings.
fn drawn_hatches(harness: &Harness<'_, KetchupApp>) -> Vec<(String, Vec<Vec<[f64; 2]>>)> {
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    (underlay.edits.added.iter())
        .filter_map(|added| match added {
            AddedObject::Drawn {
                layer,
                shape: DrawnShape::Hatch { rings_mm },
            } => Some((layer.clone(), rings_mm.clone())),
            _ => None,
        })
        .collect()
}

fn wait_for_regions(harness: &mut Harness<'_, KetchupApp>) {
    crate::tests::shell::step_until(
        harness,
        std::time::Duration::from_secs(60),
        "the closed areas found",
        KetchupApp::underlay_regions_ready,
    );
}

/// The closed polylines drawn into the drawing.
fn drawn_outlines(harness: &Harness<'_, KetchupApp>) -> Vec<Vec<[f64; 2]>> {
    let snapshot = harness.state().document.current();
    let underlay = snapshot.underlays().next().unwrap();
    (underlay.edits.added.iter())
        .filter_map(|added| match added {
            AddedObject::Drawn {
                shape:
                    DrawnShape::Polyline {
                        points_mm,
                        closed: true,
                    },
                ..
            } => Some(points_mm.clone()),
            _ => None,
        })
        .collect()
}

/// The Hatch tool taken up from its button in the tool rail, the drawing's areas found.
fn take_up_hatch(harness: &mut Harness<'_, KetchupApp>) {
    harness.state_mut().selection.clear();
    let label = harness.state().catalog.text("tool-hatch-into-underlay");
    harness.get_by_role_and_label(Role::Button, &label).click();
    settle(harness);
    let app = harness.state();
    assert_eq!(app.active_tool, ActiveTool::UnderlayHatch, "{}", app.digest);
    wait_for_regions(harness);
}

/// Peťo 2026-12-11, bod 11 (26346): with one drawing open he drew a closed L next to it
/// with the Line tool, not into the drawing, and could not hatch it. A click inside it
/// with the Hatch tool now hatches it in the drawing, its outline drawn there too, one
/// Undo step (capability review run 1550).
#[test]
fn an_area_drawn_with_the_line_tool_beside_the_drawing_is_hatched_into_it() {
    let mut harness = shell_of(imported_alone_with(ROOM));
    harness.state_mut().selection.clear();
    harness.state_mut().dispatch_command(AppCommand::Line);
    // The tools draw into the drawing alone open by default (Peťo k44459, body 5 a 11);
    // this L is drawn in the model.
    harness
        .state_mut()
        .dispatch_command(AppCommand::DrawIntoUnderlay);
    assert!(harness.state().underlay_draw_target().is_none());
    let l_shape = [
        [1000.0, 0.0],
        [1200.0, 0.0],
        [1200.0, 60.0],
        [1060.0, 60.0],
        [1060.0, 180.0],
        [1000.0, 180.0],
        [1000.0, 0.0],
    ];
    for [x, y] in l_shape {
        click(&mut harness, Vec3::new(x, y, 0.0));
    }
    harness.key_press(egui::Key::Escape);
    settle(&mut harness);
    take_up_hatch(&mut harness);
    let undo = harness.state().undo_step_count();

    // In the L's foot: hatched, the L outlined in the drawing.
    click(&mut harness, Vec3::new(1150.0, 30.0, 0.0));
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(
        app.digest.starts_with(&app.catalog.format(
            "digest-underlay-hatch-model-outline",
            &BTreeMap::from([("layer", "walls".to_owned())]),
        )),
        "{}",
        app.digest
    );
    // The hatch fills the L where the model has it.
    let (placement, segments) = app.latest_profile().unwrap();
    let corners = (segments.iter())
        .map(|segment| match segment {
            ProfileSegment::Line { start_mm, .. } => {
                let [x, y, _] = placement.transform_point([start_mm[0], start_mm[1], 0.0]);
                [x, y]
            }
            other => panic!("not a side of the L: {other:?}"),
        })
        .collect::<Vec<_>>();
    assert_eq!(corners.len(), 6, "{corners:?}");
    let hatches = drawn_hatches(&harness);
    assert_eq!(hatches.len(), 1);
    let ring = &hatches[0].1[0];
    assert_eq!(ring.len(), 6, "{ring:?}");
    for corner in &corners {
        assert!(
            ring.iter()
                .any(|p| (p[0] - corner[0]).abs() < 1e-6 && (p[1] - corner[1]).abs() < 1e-6),
            "{corner:?} not in {ring:?}"
        );
    }
    assert_eq!(drawn_outlines(&harness), vec![ring.clone()]);

    // Undo takes hatch and outline away together.
    harness.state_mut().undo();
    settle(&mut harness);
    assert!(drawn_hatches(&harness).is_empty());
    assert!(drawn_outlines(&harness).is_empty());
}

/// Peťo 2026-12-11, bod 11: with one drawing open and nothing picked, the drawing tools
/// were grey, so he drew his area with the model's Rectangle. Now they start into the only
/// drawing, the Hatch tool from its own button in the tool rail too, and a click inside
/// the model's rectangle hatches it in the drawing.
#[test]
fn with_one_drawing_the_hatch_tool_starts_unpicked_and_hatches_a_model_shape() {
    let mut harness = shell_of(imported_alone_with(ROOM));
    harness.state_mut().selection.clear();
    harness.state_mut().dispatch_command(AppCommand::Rectangle);
    click(&mut harness, Vec3::new(800.0, 0.0, 0.0));
    click(&mut harness, Vec3::new(950.0, 150.0, 0.0));
    settle(&mut harness);
    harness.state_mut().selection.clear();
    let app = harness.state();
    for command in [AppCommand::HatchIntoUnderlay, AppCommand::DrawIntoUnderlay] {
        assert!(app.command_enabled(command), "{command:?} grey");
    }
    // Its button in the tool rail on the left starts it.
    let label = app.catalog.text("tool-hatch-into-underlay");
    harness.get_by_role_and_label(Role::Button, &label).click();
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(app.active_tool, ActiveTool::UnderlayHatch, "{}", app.digest);
    let undo = app.undo_step_count();
    wait_for_regions(&mut harness);

    // Inside the model's rectangle: hatched into the drawing, outline and all.
    click(&mut harness, Vec3::new(875.0, 75.0, 0.0));
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(drawn_hatches(&harness).len(), 1);
    assert_eq!(drawn_outlines(&harness).len(), 1);

    // Inside the drawing's room: hatched, no outline added.
    wait_for_regions(&mut harness);
    click(&mut harness, Vec3::new(550.0, 100.0, 0.0));
    settle(&mut harness);
    assert_eq!(harness.state().undo_step_count(), undo + 2);
    assert_eq!(drawn_hatches(&harness).len(), 2);
    assert_eq!(drawn_outlines(&harness).len(), 1);
}

#[test]
fn a_click_inside_a_closed_area_hatches_it_in_one_undo_step() {
    let mut harness = shell_of(imported_alone_with(ROOM));
    // The room's side picked: the hatch goes on its layer.
    click(&mut harness, Vec3::new(550.0, 0.0, 0.0));
    settle(&mut harness);
    harness
        .state_mut()
        .dispatch_command(AppCommand::HatchIntoUnderlay);
    let app = harness.state();
    assert_eq!(app.active_tool, ActiveTool::UnderlayHatch, "{}", app.digest);
    assert_eq!(app.underlay_draw_target().unwrap().layer, "walls");
    let undo = app.undo_step_count();
    let digest = app.canonical_digest();
    wait_for_regions(&mut harness);

    // Outside the room: nothing.
    click(&mut harness, Vec3::new(900.0, 100.0, 0.0));
    settle(&mut harness);
    assert_eq!(harness.state().undo_step_count(), undo);
    assert_eq!(
        harness.state().digest,
        harness
            .state()
            .catalog
            .text("digest-underlay-hatch-no-area")
    );

    // Inside it: the room hatched in ANSI31, one Undo step.
    click(&mut harness, Vec3::new(550.0, 100.0, 0.0));
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    let hatches = drawn_hatches(&harness);
    assert_eq!(hatches.len(), 1);
    let (layer, rings) = &hatches[0];
    assert_eq!(layer, "walls");
    assert_eq!(rings.len(), 1);
    let mut corners = rings[0].clone();
    corners.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let expected = [[400.0, 0.0], [400.0, 200.0], [700.0, 0.0], [700.0, 200.0]];
    assert_eq!(corners.len(), 4, "{corners:?}");
    for (corner, expected) in corners.iter().zip(expected) {
        assert!(
            (corner[0] - expected[0]).abs() < 1e-6 && (corner[1] - expected[1]).abs() < 1e-6,
            "{corners:?}"
        );
    }
    let snapshot = app.document.current();
    let edits = &snapshot.underlays().next().unwrap().edits;
    let given = edits
        .rehatched_objects
        .values()
        .next()
        .expect("its pattern");
    assert_eq!(given.pattern_name(), "ANSI31");
    assert!(!given.dashes().unwrap().is_empty());

    // Undo takes it away, pattern and all.
    harness.state_mut().undo();
    settle(&mut harness);
    assert_eq!(harness.state().canonical_digest(), digest);

    // A solid fill applied on a Hatch card is what the tool draws next.
    harness.state_mut().window.styles.hatch_style = Some(HatchStyle {
        pattern: None,
        scale: 1.0,
        angle_deg: 0.0,
    });
    wait_for_regions(&mut harness);
    click(&mut harness, Vec3::new(550.0, 100.0, 0.0));
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(drawn_hatches(&harness).len(), 1);
    let snapshot = app.document.current();
    assert!(
        (snapshot.underlays().next().unwrap().edits.rehatched_objects).is_empty(),
        "solid"
    );
}

/// The kind of the one object picked in the drawing.
fn picked_kind(harness: &Harness<'_, KetchupApp>) -> String {
    let app = harness.state();
    let (_, picked) = app.picked_underlay_objects().expect("an object picked");
    let [object] = picked[..] else {
        panic!("one object picked: {picked:?}");
    };
    let snapshot = app.document.current();
    let lines = (app.cached_underlay_lines(snapshot.underlays().next().unwrap())).unwrap();
    lines.objects().objects[object as usize]
        .kind
        .name()
        .to_owned()
}

/// The rings of the one hatch drawn in Kečup as drawn now, sorted.
fn hatch_ring_now(harness: &Harness<'_, KetchupApp>) -> Vec<[f64; 2]> {
    let app = harness.state();
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let lines = app.cached_underlay_lines(underlay).unwrap();
    let id = (lines.objects().objects.iter())
        .position(|object| object.parent.is_none() && object.kind.name() == "HATCH")
        .expect("the hatch drawn");
    let hatch = ketchup_model::underlay::rehatch::hatch_of(
        &lines,
        &underlay.edits,
        u32::try_from(id).unwrap(),
        &[],
    )
    .unwrap();
    let round = |[x, y]: [f64; 2]| [(x * 1e3).round() / 1e3, (y * 1e3).round() / 1e3];
    let mut ring: Vec<_> = hatch.rings_mm[0].iter().copied().map(round).collect();
    ring.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    ring
}

/// Peťo 2026-12-11, bod 11 (k44415, snímka 26348): the room hatched with the Hatch tool, then
/// its polyline picked and a corner, then a side, moved by grips: the hatch follows each in
/// the same Undo step.
#[test]
fn a_hatch_drawn_in_kecup_follows_grips_of_the_polyline_around_it() {
    let mut harness = shell_of(imported_alone_with(ROOM));
    click(&mut harness, Vec3::new(550.0, 0.0, 0.0));
    settle(&mut harness);
    harness
        .state_mut()
        .dispatch_command(AppCommand::HatchIntoUnderlay);
    wait_for_regions(&mut harness);
    click(&mut harness, Vec3::new(550.0, 100.0, 0.0));
    settle(&mut harness);
    assert_eq!(drawn_hatches(&harness).len(), 1);

    // The room stays picked; a click on its side would take the grip there, or pick the
    // hatch lying on that side.
    harness.state_mut().dispatch_command(AppCommand::Select);
    settle(&mut harness);
    assert_eq!(picked_kind(&harness), "LWPOLYLINE", "room picked");
    assert!(harness.state().underlay_grips().is_some());
    let undo = harness.state().undo_step_count();
    super::underlay_grips_tests::drag(
        &mut harness,
        Vec3::new(700.0, 200.0, 0.0),
        Vec3::new(800.0, 250.0, 0.0),
    );
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    let near = |ring: &[[f64; 2]], x: f64, y: f64| {
        ring.iter()
            .any(|p| (p[0] - x).abs() < 5.0 && (p[1] - y).abs() < 5.0)
    };
    let ring = hatch_ring_now(&harness);
    assert!(
        near(&ring, 800.0, 250.0) && !ring.contains(&[700.0, 200.0]),
        "corner: {ring:?}"
    );

    // The middle of the bottom side, 50 mm down: both bottom corners go along.
    let undo = harness.state().undo_step_count();
    super::underlay_grips_tests::drag(
        &mut harness,
        Vec3::new(550.0, 0.0, 0.0),
        Vec3::new(550.0, -50.0, 0.0),
    );
    settle(&mut harness);
    assert_eq!(harness.state().undo_step_count(), undo + 1);
    let ring = hatch_ring_now(&harness);
    assert!(
        near(&ring, 400.0, -50.0) && near(&ring, 700.0, -50.0),
        "side: {ring:?}"
    );

    harness.state_mut().undo();
    harness.state_mut().undo();
    settle(&mut harness);
    assert_eq!(
        hatch_ring_now(&harness),
        vec![[400.0, 0.0], [400.0, 200.0], [700.0, 0.0], [700.0, 200.0]]
    );
}

/// Capability review 2026-12-11 (run 1533), snímka 26348: a footing sunk 50 mm into the
/// soil crosses the room's top side, so the area found turns at the footing. The hatch
/// drawn there still follows the room's polyline: its points on the moved side slide along
/// it, the notch the footing cuts stays where the footing is.
#[test]
fn a_hatch_follows_its_polyline_when_another_shape_crosses_its_side() {
    const FOOTING: &str = concat!(
        "0\nLWPOLYLINE\n8\nwalls\n90\n4\n70\n1\n",
        "10\n500\n20\n150\n10\n600\n20\n150\n10\n600\n20\n300\n10\n500\n20\n300\n",
    );
    let mut harness = shell_of(imported_alone_with(&format!("{ROOM}{FOOTING}")));
    click(&mut harness, Vec3::new(550.0, 0.0, 0.0));
    settle(&mut harness);
    harness
        .state_mut()
        .dispatch_command(AppCommand::HatchIntoUnderlay);
    wait_for_regions(&mut harness);
    click(&mut harness, Vec3::new(550.0, 100.0, 0.0));
    settle(&mut harness);
    assert_eq!(drawn_hatches(&harness).len(), 1);
    let drawn = hatch_ring_now(&harness);
    assert!(
        drawn.contains(&[500.0, 200.0]) && drawn.contains(&[500.0, 150.0]),
        "the notch: {drawn:?}"
    );

    harness.state_mut().dispatch_command(AppCommand::Select);
    settle(&mut harness);
    assert_eq!(picked_kind(&harness), "LWPOLYLINE", "room picked");
    assert!(harness.state().underlay_grips().is_some());
    // The room's top-right corner up by 100: the top side tilts, the footing's corners on
    // it go along.
    let undo = harness.state().undo_step_count();
    super::underlay_grips_tests::drag(
        &mut harness,
        Vec3::new(700.0, 200.0, 0.0),
        Vec3::new(700.0, 300.0, 0.0),
    );
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    let ring = hatch_ring_now(&harness);
    let near = |x: f64, y: f64| {
        ring.iter()
            .any(|p| (p[0] - x).abs() < 5.0 && (p[1] - y).abs() < 5.0)
    };
    assert!(
        near(700.0, 300.0) && !ring.contains(&[700.0, 200.0]),
        "corner: {ring:?}"
    );
    assert!(
        near(500.0, 233.3) && near(600.0, 266.7),
        "on the side: {ring:?}"
    );
    assert!(
        ring.contains(&[500.0, 150.0]) && ring.contains(&[600.0, 150.0]),
        "the notch stays: {ring:?}"
    );

    harness.state_mut().undo();
    settle(&mut harness);
    assert_eq!(hatch_ring_now(&harness), drawn);
}
