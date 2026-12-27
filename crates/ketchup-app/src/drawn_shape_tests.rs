//! Push/Pull of a drawn shape on a plain (not program) part, through the same
//! app calls the Push/Pull tool and Enter make, checked on the exact solids.
use super::*;
use ketchup_model::exact_product::ExactBodyPackage;
use std::time::Duration;

const SIZE: [f64; 3] = [100.0, 60.0, 40.0];
const VOLUME: f64 = SIZE[0] * SIZE[1] * SIZE[2];

pub(crate) fn evaluate_exact(app: &mut KetchupApp) {
    let worker = exact_worker_candidates()
        .into_iter()
        .find(|path| path.is_file())
        .expect("build ketchup-exact-worker alongside the app tests");
    app.headless_force_exact_worker_path(&worker);
    let snapshot = app.document.current();
    let task = ketchup_application::evaluation::start_exact_evaluation(
        snapshot.clone(),
        &app.file.container_data,
        &app.exact.results,
        &app.exact.topology_results,
        Some(worker),
        || {},
    );
    let products = task.wait(Duration::from_secs(60)).unwrap();
    let report = ketchup_application::evaluation::publish_exact_products(
        &mut app.document,
        &mut app.exact.results,
        &mut app.exact.topology_results,
        &task,
        products,
    )
    .unwrap();
    assert!(report.complete && report.topology_complete, "{report:?}");
    app.exact.source = Some(ketchup_application::evaluation::exact_source(&snapshot));
}

/// A rotation by `degrees` about z followed by a move to `at`.
fn placement(degrees: f64, at: [f64; 3]) -> Transform {
    let (sin, cos) = degrees.to_radians().sin_cos();
    Transform::from_matrix([
        cos, -sin, 0.0, at[0], sin, cos, 0.0, at[1], 0.0, 0.0, 1.0, at[2], 0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap()
}

/// One 100 x 60 x 40 block definition placed once per transform, so more
/// than one placement makes it a component with copies, with their exact
/// solids evaluated.
pub(crate) fn blocks(app: &mut KetchupApp, placements: &[Transform]) -> Vec<OccurrenceId> {
    let ids = place_blocks(app, placements);
    evaluate_exact(app);
    ids
}

/// The blocks of [`blocks`] before their exact solids are evaluated.
fn place_blocks(app: &mut KetchupApp, placements: &[Transform]) -> Vec<OccurrenceId> {
    let snapshot = app.document.current();
    let definition_id = DefinitionId(
        snapshot
            .definitions()
            .map(|item| item.id().0)
            .max()
            .unwrap_or(0)
            + 1,
    );
    let feature = snapshot
        .features()
        .map(|item| item.id().0)
        .max()
        .unwrap_or(0)
        + 1;
    let occurrence = snapshot
        .occurrences()
        .map(|item| item.id().0)
        .max()
        .unwrap_or(0)
        + 1;
    let mut commands = create_box_batch(
        definition_id,
        [FeatureId(feature), FeatureId(feature + 1)],
        OccurrenceId(occurrence),
        ["block", "block profile", "block extrusion", "block 1"],
        Vec3::ZERO,
        Vec3::new(SIZE[0], SIZE[1], SIZE[2]),
    )
    .commands()
    .to_vec();
    // Keep the definition and its features; place it once per transform, in
    // a document holding nothing else.
    commands.truncate(3);
    let clear = snapshot
        .occurrences()
        .map(|item| CanonicalCommand::DeleteOccurrence { id: item.id() })
        .chain(
            snapshot
                .definitions()
                .map(|item| CanonicalCommand::DeleteDefinition { id: item.id() }),
        );
    commands.splice(0..0, clear);
    let mut ids = Vec::new();
    for (index, transform) in placements.iter().enumerate() {
        let id = OccurrenceId(occurrence + index as u64);
        commands.push(CanonicalCommand::CreateOccurrence {
            id,
            definition_id,
            name: format!("block {}", index + 1),
            transform: *transform,
            parent: None,
            tags: Default::default(),
            visible: true,
        });
        ids.push(id);
    }
    app.document
        .apply_batch(&CommandBatch::new(commands))
        .unwrap();
    ids
}

/// Draws a closed shape in the plane through `origin` spanned by `x` and `y`
/// and leaves it selected, as the drawing tools do.
fn draw(
    app: &mut KetchupApp,
    origin: [f64; 3],
    x: [f64; 3],
    y: [f64; 3],
    segments: Vec<ProfileSegment>,
) -> SelectionId {
    let n = cross(x, y);
    let transform = Transform::from_matrix([
        x[0], y[0], n[0], origin[0], x[1], y[1], n[1], origin[1], x[2], y[2], n[2], origin[2], 0.0,
        0.0, 0.0, 1.0,
    ])
    .unwrap();
    assert!(app.create_segment_profile_at(
        transform,
        segments,
        true,
        "model-default-box",
        "model-default-profile"
    ));
    app.selection.primary.clone().unwrap()
}

fn rectangle(low: [f64; 2], high: [f64; 2]) -> Vec<ProfileSegment> {
    let points = [low, [high[0], low[1]], high, [low[0], high[1]]];
    (0..4)
        .map(|index| ProfileSegment::Line {
            start_mm: points[index],
            end_mm: points[(index + 1) % 4],
        })
        .collect()
}

fn push_pull(app: &mut KetchupApp, distance: &str) -> bool {
    app.set_push_pull_distance_input(distance);
    assert!(app.start_preview(), "{}", app.digest);
    assert!(app.has_drawn_shape_preview(), "{}", app.digest);
    app.confirm_preview_and_wait()
}

fn volume(app: &KetchupApp, occurrence: OccurrenceId) -> f64 {
    let snapshot = app.document.current();
    let definition_id = snapshot.occurrence(occurrence).unwrap().definition_id();
    let package = app
        .exact
        .topology_results
        .get_render(&snapshot, definition_id)
        .unwrap();
    let ExactBodyPackage::Graph(graph) = package.as_ref() else {
        panic!("an exact graph is required")
    };
    assert_eq!(graph.topology_counts[3..], [1, 1]);
    graph.volume_mm3
}

fn assert_volume(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1.0e-3 * expected,
        "{actual} != {expected}"
    );
}

#[test]
fn a_shape_on_a_side_of_a_rotated_component_mills_a_pocket_in_every_copy() {
    let mut app = KetchupApp::new();
    let turned = placement(30.0, [0.0, 0.0, 0.0]);
    let copies = blocks(&mut app, &[turned, placement(0.0, [300.0, 0.0, 0.0])]);
    let before = app.canonical_digest();
    let undo_steps = app.undo_step_count();
    // The y- face of the turned copy: u along its x, v along z.
    let m = turned.matrix();
    draw(
        &mut app,
        [0.0, 0.0, 0.0],
        [m[0], m[4], m[8]],
        [0.0, 0.0, 1.0],
        rectangle([20.0, 10.0], [50.0, 30.0]),
    );

    assert!(push_pull(&mut app, "-8"), "{}", app.digest);
    // One step drew the shape, one used it up in the pocket.
    assert_eq!(app.undo_step_count(), undo_steps + 2);
    let snapshot = app.document.current();
    assert_eq!(
        snapshot.occurrences().count(),
        2,
        "the drawn shape is used up"
    );
    let definition_id = snapshot.occurrence(copies[0]).unwrap().definition_id();
    let definition = snapshot.definition(definition_id).unwrap();
    assert!(definition.feature_ids().iter().any(|id| matches!(
        snapshot.feature(*id).unwrap().kind(),
        FeatureKind::Boolean {
            operation: BooleanOperation::Cut,
            ..
        }
    )));
    evaluate_exact(&mut app);
    for copy in copies {
        assert_volume(volume(&app, copy), VOLUME - 30.0 * 20.0 * 8.0);
    }

    app.undo();
    app.undo();
    assert_eq!(app.canonical_digest(), before);
}

#[test]
fn a_shape_pulled_out_of_a_plain_part_is_left_to_become_a_part_of_its_own() {
    let mut app = KetchupApp::new();
    let [block] = blocks(&mut app, &[placement(0.0, [10.0, 20.0, 0.0])])[..] else {
        unreachable!()
    };
    // A half disc of radius 20 on the top, bulging towards +y.
    let shape = draw(
        &mut app,
        [10.0, 20.0, 40.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        vec![
            ProfileSegment::Line {
                start_mm: [20.0, 30.0],
                end_mm: [60.0, 30.0],
            },
            ProfileSegment::CircularArc {
                start_mm: [60.0, 30.0],
                end_mm: [20.0, 30.0],
                center_mm: [40.0, 30.0],
                clockwise: false,
            },
        ],
    );
    assert!(app.drawn_shape_edit(&shape, 10.0).is_none());
    assert!(matches!(app.drawn_shape_edit(&shape, -10.0), Some(Ok(_))));
    app.set_push_pull_distance_input("10");
    assert!(app.start_preview(), "{}", app.digest);
    assert!(!app.has_drawn_shape_preview());
    assert_eq!(
        app.push_pull_preview_definition(),
        Some(shape.definition_id)
    );
    app.cancel_preview();
    evaluate_exact(&mut app);
    assert_volume(volume(&app, block), VOLUME);
}

#[test]
fn pushing_into_the_bottom_or_across_an_edge_mills_only_the_part() {
    let mut app = KetchupApp::new();
    let [block] = blocks(&mut app, &[placement(0.0, [0.0; 3])])[..] else {
        unreachable!()
    };
    // Drawn on the bottom looking up into the part: +5 goes into it.
    draw(
        &mut app,
        [0.0; 3],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        rectangle([10.0, 10.0], [30.0, 30.0]),
    );
    assert!(push_pull(&mut app, "5"), "{}", app.digest);
    evaluate_exact(&mut app);
    assert_volume(volume(&app, block), VOLUME - 20.0 * 20.0 * 5.0);

    // Half of this one lies past the end of the top face.
    draw(
        &mut app,
        [0.0, 0.0, 40.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        rectangle([80.0, 20.0], [130.0, 40.0]),
    );
    assert!(push_pull(&mut app, "-5"), "{}", app.digest);
    evaluate_exact(&mut app);
    assert_volume(volume(&app, block), VOLUME - 2000.0 - 20.0 * 20.0 * 5.0);
}

/// A shape drawn on the ground around a whole part, pulled up through all of
/// it, would mill the part away; it becomes a part of its own, as it does
/// before the part's exact solid arrives.
#[test]
fn a_shape_around_a_whole_part_pulled_through_it_becomes_a_part_of_its_own() {
    let mut app = KetchupApp::new();
    let [block] = blocks(&mut app, &[placement(0.0, [0.0; 3])])[..] else {
        unreachable!()
    };
    let ground = |app: &mut KetchupApp, segments| {
        draw(app, [0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], segments)
    };
    let around = ground(&mut app, rectangle([-10.0, -10.0], [110.0, 70.0]));
    // Short of the top it still mills a pocket from below.
    assert!(matches!(app.drawn_shape_edit(&around, 39.0), Some(Ok(_))));
    for distance in [40.0, 55.0] {
        assert!(
            app.drawn_shape_edit(&around, distance).is_none(),
            "{distance}"
        );
    }
    // The shape drawn exactly on the bottom's edges lies on nothing else: a part of its own
    // would stand in the same place.
    let edges = ground(&mut app, rectangle([0.0, 0.0], [100.0, 60.0]));
    assert!(matches!(
        app.drawn_shape_edit(&edges, 40.0),
        Some(Err(DrawnShapeRefusal::WholePart { .. }))
    ));
    // Left inside the next one, these would stay out of what it makes.
    let drawn = [&around, &edges].map(|outline| CanonicalCommand::DeleteOccurrence {
        id: outline.instance_path.root_occurrence(),
    });
    app.document
        .apply_batch(&CommandBatch::new(drawn.to_vec()))
        .unwrap();
    // A D around the part, its arc bulging past the far end.
    let d = ground(
        &mut app,
        vec![
            ProfileSegment::Line {
                start_mm: [-10.0, 160.0],
                end_mm: [-10.0, -100.0],
            },
            ProfileSegment::CircularArc {
                start_mm: [-10.0, -100.0],
                end_mm: [-10.0, 160.0],
                center_mm: [-10.0, 30.0],
                clockwise: false,
            },
        ],
    );
    assert!(app.drawn_shape_edit(&d, 40.0).is_none());
    app.set_push_pull_distance_input("40");
    assert!(app.start_preview(), "{}", app.digest);
    assert!(!app.has_drawn_shape_preview());
    assert_eq!(app.push_pull_preview_definition(), Some(d.definition_id));
    app.cancel_preview();
    evaluate_exact(&mut app);
    assert_volume(volume(&app, block), VOLUME);
}

/// Enter on a shape drawn on a part whose exact solid is still being
/// evaluated returns at once with the value parked, so the window keeps
/// painting; the frame that publishes the solid mills the pocket, one
/// revision. Before, Enter waited for the whole evaluation (~30 s on a house
/// part) with the window frozen, and cancelled it after 60 s.
#[test]
fn enter_before_the_parts_exact_solid_arrives_parks_the_value_without_waiting() {
    let mut app = KetchupApp::new();
    let [block] = place_blocks(&mut app, &[placement(0.0, [0.0; 3])])[..] else {
        unreachable!()
    };
    draw(
        &mut app,
        [0.0, 0.0, 40.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        rectangle([10.0, 10.0], [30.0, 30.0]),
    );
    let worker = exact_worker_candidates()
        .into_iter()
        .find(|path| path.is_file())
        .expect("build ketchup-exact-worker alongside the app tests");
    app.headless_force_exact_worker_path(&worker);
    let snapshot = app.document.current();
    app.exact.task = Some(ketchup_application::evaluation::start_exact_evaluation(
        snapshot.clone(),
        &app.file.container_data,
        &app.exact.results,
        &app.exact.topology_results,
        Some(worker),
        || {},
    ));
    let revision = app.document_revision();
    app.active_tool = ActiveTool::PushPull;
    app.value_box.input = "-5".into();
    assert!(!app.apply_value_input(), "{}", app.digest);
    // Enter left the evaluation to the frames: it neither took the task to
    // wait for it nor changed the document.
    assert!(app.exact.task.is_some());
    assert_eq!(app.status_key, "status-exact-pending");
    assert_eq!(app.document_revision(), revision);
    assert_eq!(app.value_input_awaits_program, Some(app.awaited_value()));

    let task = app.exact.task.take().unwrap();
    let products = task.wait(Duration::from_secs(60)).unwrap();
    ketchup_application::evaluation::publish_exact_products(
        &mut app.document,
        &mut app.exact.results,
        &mut app.exact.topology_results,
        &task,
        products,
    )
    .unwrap();
    app.exact.source = Some(ketchup_application::evaluation::exact_source(&snapshot));
    // What the frame that publishes the solid does next.
    assert!(app.apply_awaited_value(), "{}", app.digest);
    assert!(!app.value_awaits_evaluation());
    app.wait_for_confirmation();
    assert_eq!(app.document_revision(), revision + 1, "{}", app.digest);
    evaluate_exact(&mut app);
    assert_volume(volume(&app, block), VOLUME - 20.0 * 20.0 * 5.0);
}

/// A parked value the user moved on from (here: another tool) is not applied
/// when the solid arrives, and the status line says it was not, since Enter
/// no longer waits for it.
#[test]
fn a_parked_value_dropped_by_another_tool_is_announced() {
    let mut app = KetchupApp::new();
    let [block] = place_blocks(&mut app, &[placement(0.0, [0.0; 3])])[..] else {
        unreachable!()
    };
    draw(
        &mut app,
        [0.0, 0.0, 40.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        rectangle([10.0, 10.0], [30.0, 30.0]),
    );
    app.active_tool = ActiveTool::PushPull;
    app.value_box.input = "-5".into();
    app.value_input_awaits_program = Some(app.awaited_value());
    let revision = app.document_revision();
    app.active_tool = ActiveTool::Move;
    evaluate_exact(&mut app);
    assert!(!app.apply_awaited_value());
    assert!(!app.value_awaits_evaluation());
    assert_eq!(app.document_revision(), revision);
    assert_eq!(
        app.digest,
        app.catalog.format(
            "digest-awaited-value-dropped",
            &BTreeMap::from([("value", "-5".to_owned())]),
        )
    );
    assert_volume(volume(&app, block), VOLUME);
}

/// A Push/Pull drag released while a part's exact solid is still being
/// evaluated is applied when the solid arrives, as Enter is; before, the
/// release read as a click and the dragged distance was lost.
#[test]
fn a_drag_released_before_the_parts_exact_solid_arrives_waits_and_mills_the_pocket() {
    let mut app = KetchupApp::new();
    let [block] = place_blocks(&mut app, &[placement(0.0, [0.0; 3])])[..] else {
        unreachable!()
    };
    let shape = draw(
        &mut app,
        [0.0, 0.0, 40.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        rectangle([10.0, 10.0], [30.0, 30.0]),
    );
    let worker = exact_worker_candidates()
        .into_iter()
        .find(|path| path.is_file())
        .expect("build ketchup-exact-worker alongside the app tests");
    app.headless_force_exact_worker_path(&worker);
    let snapshot = app.document.current();
    app.exact.task = Some(ketchup_application::evaluation::start_exact_evaluation(
        snapshot.clone(),
        &app.file.container_data,
        &app.exact.results,
        &app.exact.topology_results,
        Some(worker),
        || {},
    ));
    let revision = app.document_revision();
    app.active_tool = ActiveTool::PushPull;
    // Pressed on the shape, dragged 5 mm down the screen, against its normal.
    let drag = PushPullDrag {
        source_document_id: snapshot.document_id(),
        source_revision: snapshot.revision_id(),
        source_digest: snapshot.canonical_digest(),
        selection: shape,
        pointer_start: Pos2::ZERO,
        extent_start_mm: 0.0,
        screen_normal: Vec2::new(0.0, -1.0),
        pixels_per_mm: 1.0,
    };
    app.update_push_pull_gesture(&drag, Pos2::new(0.0, 5.0));
    assert_eq!(app.status_key, "status-exact-pending");
    assert_eq!(app.value_input(), "-5");
    app.finish_push_pull_drag(drag);
    assert!(!app.push_pull_click_anchor_active(), "{}", app.digest);
    assert_eq!(
        app.value_input_awaits_program
            .as_ref()
            .map(|awaited| (awaited.tool, awaited.input.as_str())),
        Some((ActiveTool::PushPull, "-5"))
    );
    assert_eq!(app.document_revision(), revision);

    let task = app.exact.task.take().unwrap();
    let products = task.wait(Duration::from_secs(60)).unwrap();
    ketchup_application::evaluation::publish_exact_products(
        &mut app.document,
        &mut app.exact.results,
        &mut app.exact.topology_results,
        &task,
        products,
    )
    .unwrap();
    app.exact.source = Some(ketchup_application::evaluation::exact_source(&snapshot));
    assert_eq!(app.value_input_awaits_program, Some(app.awaited_value()));
    assert!(app.apply_value_and_wait(), "{}", app.digest);
    assert_eq!(app.document_revision(), revision + 1);
    evaluate_exact(&mut app);
    assert_volume(volume(&app, block), VOLUME - 20.0 * 20.0 * 5.0);
}

#[test]
fn a_shape_off_every_face_is_left_to_the_other_push_pull_paths() {
    let mut app = KetchupApp::new();
    blocks(&mut app, &[placement(0.0, [0.0; 3])]);
    let square = rectangle([10.0, 10.0], [30.0, 30.0]);
    let tilt = 0.5f64.sqrt();
    for (origin, y) in [
        // Floating above the part.
        ([0.0, 0.0, 100.0], [0.0, 1.0, 0.0]),
        // Through the top edge, tilted against the top.
        ([0.0, 0.0, 40.0], [0.0, tilt, tilt]),
        // In the top's plane but beside the part.
        ([150.0, 0.0, 40.0], [0.0, 1.0, 0.0]),
    ] {
        let shape = draw(&mut app, origin, [1.0, 0.0, 0.0], y, square.clone());
        assert!(
            app.drawn_shape_edit(&shape, -5.0).is_none(),
            "{origin:?} {y:?}"
        );
    }
}

/// A refused drawn shape speaks the user's language and names the rule it
/// breaks, with the part or reason it concerns.
#[test]
fn a_refused_drawn_shape_is_told_in_the_users_language() {
    use crate::drawn_shape::DrawnShapeRefusal;
    let slovak = LocaleCatalog::slovak();
    let not_buildable = DrawnShapeRefusal::NotBuildable {
        part: "stena".into(),
    }
    .rejection(&slovak);
    assert_eq!(not_buildable.code(), "error-drawn-shape-not-buildable");
    assert_eq!(
        not_buildable.reason_text(),
        "Nakreslený tvar zatiaľ nemožno vyrezať do dielu stena"
    );
    let fails = DrawnShapeRefusal::ProgramFails("riadok 3".into()).rejection(&slovak);
    assert_eq!(fails.reason_text(), "Program sa nedá vyhodnotiť: riadok 3");
    let spline = DrawnShapeRefusal::Spline.rejection(&slovak);
    assert!(
        spline
            .reason_text()
            .starts_with("Z obrysu uloženého ako jeden spline")
    );
}

#[test]
fn a_new_distance_replaces_the_preview_and_a_failed_one_clears_it() {
    let mut app = KetchupApp::new();
    let [block] = blocks(&mut app, &[placement(0.0, [0.0; 3])])[..] else {
        unreachable!()
    };
    draw(
        &mut app,
        [0.0, 0.0, 40.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        rectangle([10.0, 10.0], [30.0, 30.0]),
    );
    let before = app.canonical_digest();
    let steps = app.undo_step_count();

    app.set_push_pull_distance_input("-10");
    assert!(app.start_preview(), "{}", app.digest);
    assert!(app.has_drawn_shape_preview());
    app.set_push_pull_distance_input("-5");
    assert!(app.start_preview(), "{}", app.digest);
    assert!(app.has_drawn_shape_preview());
    // Typing the former distance back must not commit the superseded pocket.
    app.set_push_pull_distance_input("-10");
    assert!(!app.confirm_preview_and_wait());
    assert_eq!(app.canonical_digest(), before);
    assert_eq!(app.undo_step_count(), steps);

    for failed in ["invalid", "0"] {
        app.set_push_pull_distance_input("-10");
        assert!(app.start_preview(), "{}", app.digest);
        app.set_push_pull_distance_input(failed);
        assert!(!app.start_preview(), "{failed}");
        assert!(
            !app.has_drawn_shape_preview(),
            "{failed} kept the old preview"
        );
        assert!(!app.confirm_preview_and_wait(), "{failed}");
        assert_eq!(app.canonical_digest(), before);
        assert_eq!(app.undo_step_count(), steps);
    }

    assert!(push_pull(&mut app, "-10"), "{}", app.digest);
    assert_eq!(app.undo_step_count(), steps + 1);
    evaluate_exact(&mut app);
    assert_volume(volume(&app, block), VOLUME - 20.0 * 20.0 * 10.0);
}

/// Pointing at a face of a large model looks through every drawn outline once, not in every
/// frame.
#[test]
#[ignore = "perf: release timing budget, runs nightly"]
fn perf_pointing_at_a_face_among_many_outlines_stays_smooth() {
    let mut app = KetchupApp::new();
    let grid = (0..3000)
        .map(|index| {
            placement(
                0.0,
                [
                    f64::from(index % 60) * 110.0,
                    f64::from(index / 60) * 70.0,
                    0.0,
                ],
            )
        })
        .collect::<Vec<_>>();
    let parts = blocks(&mut app, &grid);
    let top = |outline: Vec<ProfileSegment>, app: &mut KetchupApp| {
        draw(
            app,
            [0.0, 0.0, SIZE[2]],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            outline,
        )
    };
    let first = top(rectangle([10.0, 10.0], [90.0, 50.0]), &mut app);
    let snapshot = app.document.current();
    let next = snapshot
        .occurrences()
        .map(|part| part.id().0)
        .max()
        .unwrap()
        + 1;
    // One more on the top of every other part.
    let more = grid.iter().skip(1).zip(next..).map(|(at, id)| {
        let lift = Transform::from_translation(0.0, 0.0, SIZE[2]).unwrap();
        CanonicalCommand::CreateOccurrence {
            id: OccurrenceId(id),
            definition_id: first.definition_id,
            name: format!("outline {id}"),
            transform: at.compose(lift),
            parent: None,
            tags: Default::default(),
            visible: true,
        }
    });
    app.document
        .apply_batch(&CommandBatch::new(more.collect()))
        .unwrap();
    evaluate_exact(&mut app);
    let snapshot = app.document.current();
    let block = SelectionId {
        definition_id: snapshot.occurrence(parts[0]).unwrap().definition_id(),
        instance_path: InstancePath::root(parts[0]),
        element: ElementId::Face {
            axis: Axis::Z,
            side: Side::Maximum,
        },
    };
    app.active_tool = ActiveTool::PushPull;
    app.selection.clear();
    app.hover.target = Some(block.clone());
    let begun = Instant::now();
    app.refresh_ring_marks(&snapshot);
    let first_look = begun.elapsed();
    assert!(app.takes_a_ring_of(&block));
    let begun = Instant::now();
    for _ in 0..100 {
        app.refresh_ring_marks(&snapshot);
    }
    let again = begun.elapsed();
    eprintln!("first look {first_look:?}, 100 frames {again:?}");
    assert!(first_look < Duration::from_secs(2), "{first_look:?}");
    assert!(
        again < first_look,
        "{again:?}, the first look {first_look:?}"
    );
}
