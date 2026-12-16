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

/// The hatches drawn into the drawing now.
fn hatch_count(app: &KetchupApp) -> usize {
    let snapshot = app.document.current();
    let Some(underlay) = snapshot.underlays().next() else {
        return 0;
    };
    (underlay.edits.added.iter())
        .filter(|added| {
            matches!(
                added,
                AddedObject::Drawn {
                    shape: DrawnShape::Hatch { .. },
                    ..
                }
            )
        })
        .count()
}

/// A DWG file holding `entities` on layer `walls`, read as the only thing of a new document,
/// as Peťo opens his drawings.
fn dwg_drawing_alone_with(entities: &str) -> KetchupApp {
    dwg_drawing_alone_with_layers(&["walls"], entities)
}

/// [`dwg_drawing_alone_with`], its layer table naming `layers`.
fn dwg_drawing_alone_with_layers(layers: &[&str], entities: &str) -> KetchupApp {
    let table = (layers.iter())
        .map(|layer| format!("0\nLAYER\n2\n{layer}\n70\n0\n62\n7\n6\nCONTINUOUS\n"))
        .collect::<String>();
    let dxf = format!(
        "{}{}{table}{}{}{entities}{}",
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n",
        format_args!(
            "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n{}\n",
            layers.len()
        ),
        "0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n",
        // A line from the origin, so the drawing lies where the plan of the other tests does.
        "0\nLINE\n8\nwalls\n10\n0\n20\n0\n11\n240\n21\n0\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plan.dwg");
    std::fs::write(&path, ketchup_dwg::dxf_to_dwg(dxf.as_bytes()).unwrap()).unwrap();
    let dialogs = dialogs::ScriptedFileDialogs::new().queue_import(ImportFormat::Dxf, &path);
    let mut app = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false)
        .with_dialogs(Box::new(dialogs));
    app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
    assert_eq!(
        app.document.current().underlays().count(),
        1,
        "{}",
        app.action_digest()
    );
    app
}

/// The Hatch tool taken up from its button in the tool rail, as Peťo does, the next click
/// right after: no waiting for the drawing's closed areas to be found.
fn take_up_hatch_and_click_at_once(harness: &mut Harness<'_, KetchupApp>, at: Vec3) {
    harness.state_mut().selection.clear();
    let label = harness.state().catalog.text("tool-hatch-into-underlay");
    harness.get_by_role_and_label(Role::Button, &label).click();
    harness.step();
    let app = harness.state();
    assert_eq!(app.active_tool, ActiveTool::UnderlayHatch, "{}", app.digest);
    click(harness, at);
}

fn wait_for_a_hatch(harness: &mut Harness<'_, KetchupApp>) {
    crate::tests::shell::step_until(
        harness,
        std::time::Duration::from_secs(60),
        "the click hatched",
        |app| hatch_count(app) > 0,
    );
}

/// The drawing's closed areas found, as they are a moment after it is opened; the searches
/// started from now on wait until the returned hold lets them go.
fn areas_found_then_held(
    harness: &mut Harness<'_, KetchupApp>,
) -> (
    std::sync::Arc<crate::live_bridge::underlay_regions::HoldAhead>,
    crate::tests::shell::HangGuard,
) {
    crate::tests::shell::step_until(
        harness,
        std::time::Duration::from_secs(60),
        "the closed areas found",
        KetchupApp::underlay_regions_ready,
    );
    let hold = crate::live_bridge::underlay_regions::HoldAhead::hold();
    let held = hold.clone();
    let guard = crate::tests::shell::hang_guard("the search of the closed areas", move || {
        held.let_go();
    });
    (hold, guard)
}

/// Peťo #16428 k44473, bod 11: in 0.6.2 he opened his DWG, drew a polygon, took up Šrafa
/// and clicked inside the polygon or a room of the DWG, and nothing was hatched; in 0.6.1
/// a room was. The polygon goes into the drawing now, so its closed areas are found again,
/// and the click came while they were: it is hatched once they are found.
fn hatch_at_once_after_a_polygon(at: Vec3) {
    // A drawing of its own: the areas another test found are not these.
    let mark = "0\nLINE\n8\nwalls\n10\n100\n20\n250\n11\n140\n21\n260\n";
    let mut harness = shell_of(dwg_drawing_alone_with(&format!("{ROOM}{mark}")));
    let (hold, guard) = areas_found_then_held(&mut harness);
    harness.state_mut().selection.clear();
    harness.state_mut().dispatch_command(AppCommand::Polygon);
    click(&mut harness, Vec3::new(850.0, 100.0, 0.0));
    click(&mut harness, Vec3::new(930.0, 100.0, 0.0));
    settle(&mut harness);
    harness.key_press(egui::Key::Escape);
    settle(&mut harness);
    let undo = harness.state().undo_step_count();
    take_up_hatch_and_click_at_once(&mut harness, at);
    hold.let_go();
    drop(guard);
    wait_for_a_hatch(&mut harness);
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(hatch_count(app), 1, "{}", app.digest);
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
}

#[test]
fn hatch_at_once_after_a_polygon_fills_the_dwg_room() {
    hatch_at_once_after_a_polygon(Vec3::new(550.0, 100.0, 0.0));
}

#[test]
fn hatch_at_once_after_a_polygon_fills_the_polygon() {
    hatch_at_once_after_a_polygon(Vec3::new(850.0, 100.0, 0.0));
}

/// A click of Šrafa while the closed areas of a drawing just opened are still being found
/// is not lost: the area is hatched on the frame they are found, as Pull area does.
#[test]
fn a_hatch_click_while_the_areas_are_found_hatches_once_they_are() {
    let hold = crate::live_bridge::underlay_regions::HoldAhead::hold();
    let held = hold.clone();
    let guard = crate::tests::shell::hang_guard("the search of the closed areas", move || {
        held.let_go();
    });
    let mark = "0\nLINE\n8\nwalls\n10\n100\n20\n270\n11\n150\n21\n280\n";
    let mut harness = shell_of(dwg_drawing_alone_with(&format!("{ROOM}{mark}")));
    let undo = harness.state().undo_step_count();
    take_up_hatch_and_click_at_once(&mut harness, Vec3::new(550.0, 100.0, 0.0));
    let app = harness.state();
    assert!(!app.underlay_regions_ready());
    assert_eq!(hatch_count(app), 0);
    hold.let_go();
    drop(guard);
    wait_for_a_hatch(&mut harness);
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(hatch_count(app), 1, "{}", app.digest);
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
}

/// Whether every corner of `ring` lies within 5 mm of one of `corners` and the other way
/// round: clicks land on pixels.
fn ring_is(ring: &[[f64; 2]], corners: &[[f64; 2]]) -> bool {
    let near = |a: &[f64; 2], b: &[f64; 2]| (a[0] - b[0]).abs() < 5.0 && (a[1] - b[1]).abs() < 5.0;
    ring.iter().all(|p| corners.iter().any(|c| near(p, c)))
        && corners.iter().all(|c| ring.iter().any(|p| near(p, c)))
}

/// Peťo #16428 k44487, bod 11: in his DWG he drew a rectangle with Obdĺžnik in the yard
/// around the house and clicked inside it with Šrafa: the whole yard, 836 m², was hatched,
/// not the rectangle. The yard's outline lies on a layer of its own, so the rectangle was
/// taken for a fitting standing in it. Šrafa hatches the closed area clicked, as AutoCAD's
/// pick point does: the rectangle.
#[test]
fn a_rectangle_drawn_inside_an_area_of_another_layer_is_hatched_itself() {
    const YARD: &str = concat!(
        "0\nLWPOLYLINE\n8\nyard\n90\n4\n70\n1\n",
        "10\n-200\n20\n-300\n10\n1400\n20\n-300\n10\n1400\n20\n600\n10\n-200\n20\n600\n",
    );
    let app = dwg_drawing_alone_with_layers(&["walls", "yard"], &format!("{ROOM}{YARD}"));
    let mut harness = shell_of(app);
    wait_for_regions(&mut harness);
    harness.state_mut().selection.clear();
    harness.state_mut().dispatch_command(AppCommand::Rectangle);
    click(&mut harness, Vec3::new(850.0, 50.0, 0.0));
    click(&mut harness, Vec3::new(950.0, 150.0, 0.0));
    settle(&mut harness);
    let rectangle = [[850.0, 50.0], [950.0, 50.0], [950.0, 150.0], [850.0, 150.0]];
    let outlines = drawn_outlines(&harness);
    assert!(
        outlines.len() == 1 && ring_is(&outlines[0], &rectangle),
        "{outlines:?}"
    );
    take_up_hatch(&mut harness);

    click(&mut harness, Vec3::new(900.0, 100.0, 0.0));
    settle(&mut harness);
    let hatches = drawn_hatches(&harness);
    assert_eq!(hatches.len(), 1, "{}", harness.state().digest);
    let rings = &hatches[0].1;
    assert!(
        rings.len() == 1 && ring_is(&rings[0], &rectangle),
        "{rings:?}"
    );
}

/// Peťo #16428 k44487: in `Kontrolný model.dwg` and `Srafy vzorkovník projekty.dwg` a
/// rectangle was not drawn: "the drawing has no layer \"0\"". Every DXF and DWG drawing has
/// layer 0; drawn on, it is added to the drawing, shown, in the same Undo step.
#[test]
fn drawing_on_layer_zero_of_a_drawing_without_it_adds_the_layer() {
    let mut harness = shell_of(dwg_drawing_alone_with(ROOM));
    let has_zero = |harness: &Harness<'_, KetchupApp>| {
        let snapshot = harness.state().document.current();
        let underlay = snapshot.underlays().next().unwrap();
        (underlay.layers.iter().find(|layer| layer.name == "0"))
            .is_some_and(|layer| snapshot.tag(layer.tag).is_some_and(|tag| tag.visible()))
    };
    assert!(!has_zero(&harness));
    harness.state_mut().selection.clear();
    harness.state_mut().dispatch_command(AppCommand::Rectangle);
    let underlay = harness.state().underlay_draw_target().unwrap().underlay;
    harness.state_mut().gesture.underlay_draw = Some(super::underlay_draw::UnderlayDrawTarget {
        underlay,
        layer: "0".to_owned(),
    });
    let undo = harness.state().undo_step_count();
    click(&mut harness, Vec3::new(850.0, 50.0, 0.0));
    click(&mut harness, Vec3::new(950.0, 150.0, 0.0));
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(has_zero(&harness));
    let snapshot = harness.state().document.current();
    let drawn = (snapshot.underlays().next().unwrap().edits.added.iter())
        .filter(|added| matches!(added, AddedObject::Drawn { layer, .. } if layer == "0"))
        .count();
    assert_eq!(drawn, 1);
    // Drawn where it shows: its lines are on the drawing's layer 0.
    let app = harness.state();
    let lines = app
        .cached_underlay_lines(snapshot.underlays().next().unwrap())
        .unwrap();
    let zero = (snapshot.underlays().next().unwrap().layers.iter())
        .position(|layer| layer.name == "0")
        .unwrap();
    assert!(lines.layers()[zero].points_mm().len() >= 4);

    harness.state_mut().undo();
    settle(&mut harness);
    assert!(!has_zero(&harness));
    assert!(drawn_outlines(&harness).is_empty());
}

/// Peťo #16428 k44487: his DWG has 208 363 straight pieces, more than one search for closed
/// areas takes, so Šrafa hatched nothing anywhere in it. The areas are looked for around
/// the click instead, in squares growing until the area found lies inside one: an area
/// inside the square is the area the whole drawing has there.
#[test]
fn the_area_around_a_click_is_found_in_a_drawing_too_large_to_search_whole() {
    let rooms = (0..6)
        .flat_map(|i| (0..6).map(move |j| (f64::from(i) * 100.0, f64::from(j) * 100.0)))
        .map(|(x, y)| {
            format!(
                "0\nLWPOLYLINE\n8\nwalls\n90\n4\n70\n1\n10\n{x}\n20\n{y}\n10\n{}\n20\n{y}\n10\n{}\n20\n{}\n10\n{x}\n20\n{}\n",
                x + 100.0,
                x + 100.0,
                y + 100.0,
                y + 100.0
            )
        })
        .collect::<String>();
    let app = dwg_drawing_alone_with(&rooms);
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let lines = app.cached_underlay_lines(underlay).unwrap();
    let near = |point: [f64; 2], limit: usize| {
        crate::live_bridge::underlay_regions::region_near(&snapshot, underlay, &lines, point, limit)
    };
    // 36 rooms of 4 pieces and the line from the origin, five times what one search takes;
    // a square around the room clicked also crosses its eight neighbours: 24 pieces.
    let room = near([250.0, 250.0], 30).unwrap().expect("the room clicked");
    let local = |point: [f64; 2]| underlay.to_local(point);
    let [low, high] = [local([200.0, 200.0]), local([300.0, 300.0])];
    assert!(
        (room.bounds[0][0] - low[0]).abs() < 1e-6
            && (room.bounds[0][1] - low[1]).abs() < 1e-6
            && (room.bounds[1][0] - high[0]).abs() < 1e-6
            && (room.bounds[1][1] - high[1]).abs() < 1e-6,
        "{room:?}"
    );
    assert!(room.holes.is_empty(), "{room:?}");
    // Beside the drawing: no area.
    assert!(near([5_000.0, 5_000.0], 1_000).unwrap().is_none());
    // Fewer pieces than any room has: refused, and said how many there were.
    assert!(matches!(
        near([250.0, 250.0], 3),
        Err(crate::live_bridge::underlay_regions::NearError::TooManyLines { .. })
    ));
}
