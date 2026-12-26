//! Exact parts keep their snaps across edits that leave them as they were
//! and across moves; only an edited part builds its snaps again.

use super::*;
use crate::scene_snapping::BACKGROUND_SNAP_TRIANGLES;
use ketchup_model::exact_product::ExactBodyPackage;

const SECOND: DefinitionId = DefinitionId(100);
const SECOND_BODY: FeatureId = FeatureId(102);

fn viewport() -> Rect {
    Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))
}

/// Pointers across the whole viewport.
fn pointers() -> Vec<Pos2> {
    (0..60)
        .flat_map(|x| (0..45).map(move |y| Pos2::new(x as f32 * 20.0, y as f32 * 20.0)))
        .collect()
}

fn snaps(app: &KetchupApp, pointers: &[Pos2]) -> Vec<Option<SnapResult>> {
    pointers
        .iter()
        .map(|pointer| app.scene_snap_at_screen(*pointer, viewport(), 8.0, None))
        .collect()
}

/// The current revision's exact packages of `bodies`, as an evaluation
/// publishes them.
fn install(app: &mut KetchupApp, bodies: &[(DefinitionId, FeatureId)]) {
    install_with_mid(app, bodies, None);
}

/// Triangles of a mid-size part: under the 20,000 that alone once built a
/// part's snaps on other threads, like the reference import's 5,828.
const MID_TRIANGLES: usize = 6_000;

/// As `install`, with the mesh of `mid`'s body mid-size.
fn install_with_mid(
    app: &mut KetchupApp,
    bodies: &[(DefinitionId, FeatureId)],
    mid: Option<FeatureId>,
) {
    let snapshot = app.document.current();
    app.exact.results.clear();
    for (definition, body) in bodies {
        let package = ketchup_model::testing::box_package(
            &snapshot,
            *definition,
            *body,
            "result",
            &[
                ExactFaceRole::Top,
                ExactFaceRole::Bottom,
                ExactFaceRole::LinearSide,
            ],
        )
        .expect("a box compiles to an exact graph");
        let package = if mid == Some(*body) {
            mid_size(package)
        } else {
            package
        };
        app.exact
            .results
            .insert_current(&snapshot, Arc::new(package))
            .unwrap();
    }
    // As published: a frame starts no evaluation whose result replaces them.
    app.exact.source = Some(ketchup_application::evaluation::exact_source(&snapshot));
}

/// `package` with its triangles repeated to `MID_TRIANGLES`: the same snaps
/// from a mid-size mesh.
fn mid_size(package: ExactBodyPackage) -> ExactBodyPackage {
    let ExactBodyPackage::Graph(mut graph) = package else {
        panic!("a box package is a graph package");
    };
    let times = MID_TRIANGLES.div_ceil(graph.triangles.len());
    graph.triangles = graph.triangles.repeat(times).into();
    graph.triangle_face_ordinals = graph.triangle_face_ordinals.repeat(times).into();
    ExactBodyPackage::Graph(graph)
}

/// Snaps the store has, after it is emptied, built from scratch.
fn rebuilt(app: &KetchupApp, pointers: &[Pos2]) -> Vec<Option<SnapResult>> {
    app.hover.snap_parts.clear();
    *app.hover.projection_cache.borrow_mut() = None;
    snaps(app, pointers)
}

/// A moved part offers its snaps where it went from the very snaps it had:
/// none is built again, and they are the snaps built from scratch there.
#[test]
fn moving_a_part_keeps_its_snaps_and_snaps_where_it_went() {
    let mut app = KetchupApp::new();
    install(&mut app, &[(INITIAL_BOX_DEFINITION, FeatureId(2))]);
    let pointers = pointers();
    let before = snaps(&app, &pointers);
    assert!(
        before.iter().flatten().count() > 50,
        "the view must reach many snaps"
    );
    assert_eq!(app.hover.snap_parts.started(), (1, 0));
    // The 20-pixel grid can miss every corner by more than the 8-pixel
    // reach; a 4-pixel grid cannot.
    let corner = (0..300)
        .flat_map(|x| (0..225).map(move |y| Pos2::new(x as f32 * 4.0, y as f32 * 4.0)))
        .find_map(|pointer| {
            app.scene_snap_at_screen(pointer, viewport(), 8.0, None)
                .filter(|snap| snap.kind == SnapKind::Endpoint)
        })
        .expect("the box has corners on screen")
        .position_mm;

    let shift = Vec3::new(10.0, -5.0, 3.0);
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceTransform {
                id: OccurrenceId(1),
                transform: Transform::from_translation(shift.x, shift.y, shift.z).unwrap(),
            },
        ]))
        .unwrap();
    let moved = app.document.current();
    app.rebind_exact_results(&moved);
    assert!(
        app.exact.results.render_values(&moved).next().is_some(),
        "the moved part keeps its exact package"
    );
    let kept = snaps(&app, &pointers);
    assert_eq!(
        app.hover.snap_parts.started(),
        (1, 0),
        "a moved part's snaps are not built again"
    );
    let rect = viewport();
    let moved_corner = corner + shift;
    let pointer = app.project(moved_corner, rect) + Vec2::new(2.0, 1.0);
    assert_eq!(
        app.scene_snap_at_screen(pointer, rect, 8.0, None)
            .map(|snap| snap.position_mm),
        Some(moved_corner),
        "the corner snaps where the part went"
    );
    assert_ne!(kept, before);
    assert_eq!(kept, rebuilt(&app, &pointers), "the kept snaps are stale");
    assert_eq!(app.hover.snap_parts.started(), (2, 0));
}

const BODIES: [(DefinitionId, FeatureId); 2] = [
    (INITIAL_BOX_DEFINITION, FeatureId(2)),
    (SECOND, SECOND_BODY),
];

/// The default box and a second box beside it.
fn two_boxes() -> KetchupApp {
    let mut app = KetchupApp::new();
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: SECOND,
                name: "Second box".to_owned(),
            },
            CanonicalCommand::CreateFeature {
                id: FeatureId(101),
                definition_id: SECOND,
                name: "Profile".to_owned(),
                kind: FeatureKind::polygon(&[[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]]),
            },
            CanonicalCommand::CreateFeature {
                id: SECOND_BODY,
                definition_id: SECOND,
                name: "Extrusion".to_owned(),
                kind: FeatureKind::extrusion(
                    FeatureId(101),
                    Dimension::from_decimal("10").unwrap(),
                ),
            },
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(100),
                definition_id: SECOND,
                name: "Second box".to_owned(),
                transform: Transform::from_translation(150.0, 0.0, 0.0).unwrap(),
                parent: None,
                tags: Default::default(),
                visible: true,
            },
        ]))
        .unwrap();
    install(&mut app, &BODIES);
    app
}

/// Gives the second box `height` and publishes both boxes' results.
fn edit_second(app: &mut KetchupApp, height: &str) {
    assert!(
        app.apply_batch_with_work_recovery(&CommandBatch::new(vec![
            CanonicalCommand::SetFeatureDimension {
                id: SECOND_BODY,
                dimension: Dimension::from_decimal(height).unwrap(),
            },
        ]))
        .is_ok()
    );
    install(app, &BODIES);
    app.start_scene_part_snaps();
}

/// An edit of one of two parts builds only that part's snaps, on another
/// thread as soon as its result is published, and the click after it gets
/// the edited part's snaps; an undo builds none.
#[test]
fn editing_one_part_rebuilds_only_its_snaps() {
    let mut app = two_boxes();
    let pointers = pointers();
    let first = snaps(&app, &pointers);
    assert_eq!(app.hover.snap_parts.started(), (2, 0));

    // Every missing part counts as large from now on.
    app.hover.background_snap_triangles = 0;
    edit_second(&mut app, "30");
    assert_eq!(
        app.hover.snap_parts.started(),
        (3, 1),
        "publishing the edit starts building the edited part's snaps, and only those"
    );
    app.active_tool = ActiveTool::Line;
    app.wait_for_scene_snaps();
    let edited = snaps(&app, &pointers);
    assert_eq!(app.hover.snap_parts.started(), (3, 1));
    assert_ne!(edited, first, "the taller box snaps elsewhere");

    assert!(app.undo());
    install(&mut app, &BODIES);
    assert_eq!(snaps(&app, &pointers), first, "undo gives the snaps back");
    assert_eq!(
        app.hover.snap_parts.started(),
        (3, 1),
        "undo builds no snaps"
    );
}

/// Each of four edits builds its part's snaps once, and four undos find
/// every earlier revision's snaps in the store.
#[test]
fn undoing_four_edits_builds_no_snaps() {
    let mut app = two_boxes();
    let pointers = pointers();
    let mut revisions = vec![snaps(&app, &pointers)];
    for height in ["20", "30", "40", "50"] {
        edit_second(&mut app, height);
        revisions.push(snaps(&app, &pointers));
    }
    assert_eq!(
        app.hover.snap_parts.started(),
        (6, 0),
        "each edit builds only the edited part, once"
    );
    revisions.pop();
    while let Some(revision) = revisions.pop() {
        assert!(app.undo());
        install(&mut app, &BODIES);
        assert_eq!(
            snaps(&app, &pointers),
            revision,
            "undo gives the snaps back"
        );
    }
    assert_eq!(
        app.hover.snap_parts.started(),
        (6, 0),
        "four undos build no snaps"
    );
}

/// Three quick edits of a part build its snaps once, for the last edit:
/// each newer edit replaces the build still waiting for the older one.
#[test]
fn quick_edits_of_a_part_build_its_snaps_once_for_the_last_edit() {
    let mut app = two_boxes();
    let pointers = pointers();
    snaps(&app, &pointers);
    assert_eq!(app.hover.snap_parts.started(), (2, 0));

    app.hover.background_snap_triangles = 0;
    app.hover.snap_parts.hold_builds();
    for height in ["20", "30", "40"] {
        edit_second(&mut app, height);
        snaps(&app, &pointers);
    }
    assert_eq!(app.hover.snap_parts.started(), (5, 3));
    app.hover.snap_parts.run_held_builds();
    assert_eq!(
        app.hover.snap_parts.built_elsewhere(),
        1,
        "only the last edit's snaps are built"
    );
    let last = snaps(&app, &pointers);
    assert_eq!(app.hover.snap_parts.built_elsewhere(), 1);

    app.hover.background_snap_triangles = usize::MAX;
    assert_eq!(
        last,
        rebuilt(&app, &pointers),
        "the snaps are the last edit's"
    );
}

/// A hover frame whose part list the store's thread has not answered snaps
/// to no part and asks for another frame; once the thread answers, that
/// frame snaps to the part with the pointer where it was, and the click
/// after takes the list the hover kept: it sends no ask.
#[test]
fn a_hover_frame_snaps_to_a_part_once_its_list_comes_without_a_pointer_move() {
    let mut app = KetchupApp::new();
    install(&mut app, &[(INITIAL_BOX_DEFINITION, FeatureId(2))]);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(Vec2::new(1600.0, 1000.0))
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.step();
    let rect = harness
        .state()
        .viewport_rect()
        .expect("the viewport is laid out");
    // A part's snaps are numbered from 2^30 (`PART_INDEX_BASE`), and the
    // box's profile has no circle, numbered from 2^31: a pointer whose
    // snap is numbered so snaps to the part.
    let of_part = |snap: &SnapResult| matches!(snap.reference.element, ElementId::Snap { index, .. } if index >= 1 << 30);
    let (pointer, part_snap) = (0..267)
        .flat_map(|x| (0..167).map(move |y| Pos2::new(x as f32 * 6.0, y as f32 * 6.0)))
        .filter(|pointer| rect.contains(*pointer))
        .find_map(|pointer| {
            harness
                .state()
                .scene_snap_at_screen(pointer, rect, 8.0, None)
                .filter(of_part)
                .map(|snap| (pointer, snap.reference))
        })
        .expect("the part has a snap of its own on screen");
    let snapped = |harness: &egui_kittest::Harness<'_, KetchupApp>| {
        harness
            .state()
            .hover
            .snap
            .as_ref()
            .map(|snap| snap.reference.clone())
    };
    *harness.state().hover.projection_cache.borrow_mut() = None;
    let blocked = harness.state().hover.snap_parts.block_asks();
    let (done, finished) = std::sync::mpsc::channel();
    let release = Arc::clone(&blocked);
    // Meets the store's thread if the hover frame hangs that long.
    let watchdog = std::thread::spawn(move || {
        let hung = finished
            .recv_timeout(std::time::Duration::from_secs(10))
            .is_err();
        if hung {
            release.wait();
        }
        hung
    });
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(pointer));
    harness.step();
    let hung = done.send(()).is_err() || watchdog.join().expect("the watchdog ends");
    if !hung {
        blocked.wait();
    }
    assert!(!hung, "the hover frame waited for the blocked store thread");
    assert!(
        !harness.state().hover.snap.as_ref().is_some_and(of_part),
        "the hover snapped to a part it had no list for: {:?}",
        harness.state().hover.snap
    );
    harness.state().hover.snap_parts.settled();
    // No pointer event: the frame asked for comes with the pointer still.
    harness.step();
    // What the hover frame asked for, read after the frame that followed.
    assert!(
        harness
            .ctx
            .repaint_causes()
            .iter()
            .any(|cause| cause.file.ends_with("scene_snapping.rs")),
        "the hover frame asked for no frame to show the parts: {:?}",
        harness.ctx.repaint_causes()
    );
    assert_eq!(
        snapped(&harness),
        Some(part_snap),
        "the frame after the list came snaps to no part"
    );
    let asks = harness.state().hover.snap_parts.asks_sent();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: pointer,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    assert_eq!(
        harness.state().hover.snap_parts.asks_sent(),
        asks,
        "the click asked for the parts again"
    );
}

/// A corner the pointer holds past the reach that acquires it is still held
/// once the snaps are built again: the frame that went without them let it go.
#[test]
fn a_held_corner_outlasts_a_frame_without_snaps() {
    let mut app = KetchupApp::new();
    install(&mut app, &[(INITIAL_BOX_DEFINITION, FeatureId(2))]);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(Vec2::new(1600.0, 1000.0))
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.step();
    harness.state().hover.snap_parts.settled();
    let corner = harness
        .state()
        .viewport_position(Vec3::new(0.0, 0.0, 20.0))
        .expect("the corner is on screen");
    let hover = |harness: &mut egui_kittest::Harness<'_, KetchupApp>, right: f32| {
        let pointer = corner + Vec2::new(right, 0.0);
        let events = &mut harness.input_mut().events;
        events.push(egui::Event::PointerMoved(pointer));
        harness.step();
        harness.state().hovered_snap_kind()
    };
    assert_eq!(hover(&mut harness, 7.0), Some(SnapKind::Endpoint));
    *harness.state().hover.projection_cache.borrow_mut() = None;
    let blocked = harness.state().hover.snap_parts.block_asks();
    let without = hover(&mut harness, 10.0);
    let awaited = harness.state().hover_awaits_snaps();
    blocked.wait();
    assert_ne!(without, Some(SnapKind::Endpoint));
    assert!(awaited, "the frame had its snaps");
    harness.state().hover.snap_parts.settled();
    harness.step();
    assert_eq!(
        harness.state().hovered_snap_kind(),
        Some(SnapKind::Endpoint)
    );
    // Let go past the reach that holds it, it is not acquired from there.
    assert_ne!(hover(&mut harness, 14.0), Some(SnapKind::Endpoint));
    assert_ne!(hover(&mut harness, 10.0), Some(SnapKind::Endpoint));
}

/// A hover frame whose part list has come but whose part another thread
/// still builds snaps to no part and asks for another frame; once the build
/// ends, that frame snaps to the part with the pointer where it was.
#[test]
fn a_hover_frame_snaps_to_a_part_once_its_build_ends_without_a_pointer_move() {
    let mut app = KetchupApp::new();
    install(&mut app, &[(INITIAL_BOX_DEFINITION, FeatureId(2))]);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(Vec2::new(1600.0, 1000.0))
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.step();
    let rect = harness
        .state()
        .viewport_rect()
        .expect("the viewport is laid out");
    // Snaps numbered from 2^30 (`PART_INDEX_BASE`) are the part's.
    let of_part = |snap: &SnapResult| matches!(snap.reference.element, ElementId::Snap { index, .. } if index >= 1 << 30);
    let (pointer, part_snap) = (0..267)
        .flat_map(|x| (0..167).map(move |y| Pos2::new(x as f32 * 6.0, y as f32 * 6.0)))
        .filter(|pointer| rect.contains(*pointer))
        .find_map(|pointer| {
            harness
                .state()
                .scene_snap_at_screen(pointer, rect, 8.0, None)
                .filter(of_part)
                .map(|snap| (pointer, snap.reference))
        })
        .expect("the part has a snap of its own on screen");
    // The part is built again, on another thread, which stalls.
    harness.state().hover.snap_parts.clear();
    *harness.state().hover.projection_cache.borrow_mut() = None;
    harness.state_mut().hover.background_snap_triangles = 0;
    let (stall, ended) = harness.state().hover.snap_parts.stall_next_build();
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(pointer));
    harness.step();
    // The list has come and the part's build has begun.
    harness.state().hover.snap_parts.settled();
    stall[0].wait();
    harness.step();
    let stalled = harness.state().hover.snap.clone();
    stall[1].wait();
    ended
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the part's build ends");
    assert!(
        !stalled.as_ref().is_some_and(of_part),
        "the hover snapped to a part still being built: {stalled:?}"
    );
    // No pointer event: the frame asked for comes with the pointer still.
    harness.step();
    assert!(
        harness
            .ctx
            .repaint_causes()
            .iter()
            .any(|cause| cause.file.ends_with("scene_snapping.rs")),
        "the hover frame asked for no frame to show the part: {:?}",
        harness.ctx.repaint_causes()
    );
    assert_eq!(
        harness
            .state()
            .hover
            .snap
            .as_ref()
            .map(|snap| snap.reference.clone()),
        Some(part_snap),
        "the frame after the build ended snaps to no part"
    );
}

/// An edited part of a few thousand triangles builds its snaps on another
/// thread, not on the hover frame: hovers during the build build none, and
/// once it is done they snap to the edited part as a build from scratch
/// does.
#[test]
fn an_edited_mid_size_part_builds_its_snaps_on_another_thread() {
    assert!((BACKGROUND_SNAP_TRIANGLES..20_000).contains(&MID_TRIANGLES));
    let mut app = two_boxes();
    install_with_mid(&mut app, &BODIES, Some(SECOND_BODY));
    let pointers = pointers();
    app.active_tool = ActiveTool::Line;
    app.wait_for_scene_snaps();
    let first = snaps(&app, &pointers);
    assert_eq!(app.hover.snap_parts.started(), (2, 2));

    app.hover.snap_parts.hold_builds();
    let built = app.hover.snap_parts.built_elsewhere();
    assert!(
        app.apply_batch_with_work_recovery(&CommandBatch::new(vec![
            CanonicalCommand::SetFeatureDimension {
                id: SECOND_BODY,
                dimension: Dimension::from_decimal("30").unwrap(),
            },
        ]))
        .is_ok()
    );
    install_with_mid(&mut app, &BODIES, Some(SECOND_BODY));
    app.start_scene_part_snaps();
    assert_eq!(
        app.hover.snap_parts.started(),
        (3, 3),
        "publishing the edit starts building the edited part's snaps on another thread"
    );
    snaps(&app, &pointers);
    assert_eq!(
        app.hover.snap_parts.started(),
        (3, 3),
        "hovers during the build build no part's snaps"
    );
    assert_eq!(app.hover.snap_parts.built_elsewhere(), built);

    app.hover.snap_parts.run_held_builds();
    assert_eq!(app.hover.snap_parts.built_elsewhere(), built + 1);
    let edited = snaps(&app, &pointers);
    assert_eq!(app.hover.snap_parts.started(), (3, 3));
    assert_ne!(edited, first, "the taller box snaps elsewhere");
    app.hover.background_snap_triangles = usize::MAX;
    assert_eq!(
        edited,
        rebuilt(&app, &pointers),
        "once built, the edited part's snaps are the ones built from scratch"
    );
}
