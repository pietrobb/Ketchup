use super::*;
use crate::planar_push_pull::tests::{TEST_PRISM_DEFINITION, prism};

/// A right prism 12 mm high with its top or bottom picked and Push/Pull open.
fn picked_prism() -> KetchupApp {
    let mut app = prism(
        &[[0.0, 0.0], [40.0, 0.0], [0.0, 30.0]],
        Transform::identity(),
    );
    let level = (0..5).any(|ordinal| {
        assert!(app.select_topological_locator(TopologicalPickLocator {
            instance_path: InstancePath::root(OccurrenceId(1)),
            producer_feature_id: FeatureId(2),
            kind: TopologicalElementKind::Face,
            ordinal,
        }));
        (app.selection.primary.as_ref())
            .and_then(|face| app.selected_planar_face(face))
            .is_some_and(|face| face.normal.z.abs() > 0.99)
    });
    assert!(level);
    app
}

fn moved(app: &mut KetchupApp, distance: &str) {
    app.set_push_pull_distance_input(distance);
    assert!(app.start_preview(), "{}", app.digest);
}

fn shown_height(app: &KetchupApp) -> Option<f64> {
    let [low, high] = app.live_preview_package(TEST_PRISM_DEFINITION)?.bounds_mm();
    Some(high[2] - low[2])
}

/// Longest a test waits for one solid.
const PATIENCE: Duration = Duration::from_secs(60);
const BOX_MM3: f64 = 40.0 * 30.0 * 12.0;

/// A box with the chamfer of one of its edges previewed. A chamfer draws nothing of its own
/// for a value that is still calculated.
fn chamfered_box() -> KetchupApp {
    let outline = [[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]];
    let mut app = prism(&outline, Transform::identity());
    let edge = TopologicalPickLocator {
        instance_path: InstancePath::root(OccurrenceId(1)),
        producer_feature_id: FeatureId(2),
        kind: TopologicalElementKind::Edge,
        ordinal: 1,
    };
    assert!(
        app.prepare_general_finish(edge, GeneralFinishKind::Chamfer, 1.0),
        "{}",
        app.digest
    );
    app
}

fn typed(app: &mut KetchupApp, amount: &str) {
    app.value_box.input = amount.to_owned();
    app.preview_typed_value();
}

/// What the chamfer shown takes off the box.
fn removed_mm3(app: &KetchupApp) -> Option<f64> {
    Some(BOX_MM3 - app.live_preview_volume_mm3()?)
}

#[test]
fn values_changed_while_a_solid_is_calculated_start_one_more_evaluation_for_the_last() {
    let mut app = chamfered_box();
    let before = app.canonical_digest();
    app.start_live_preview_now();
    assert_eq!(app.digest, app.catalog.text("status-exact-calculating"));
    let first = app.exact.live.running_source().cloned();
    for amount in ["2", "3", "4"] {
        typed(&mut app, amount);
        app.ask_for_previewed_edit();
        assert!(
            app.exact.live.running_source() == first.as_ref(),
            "a newer value stops no evaluation"
        );
    }
    app.finish_live_preview(PATIENCE);
    let one = removed_mm3(&app).expect("the last solid stays until the newer one is there");

    app.start_live_preview_now();
    assert!(app.exact.live.running_source() != first.as_ref());
    assert_eq!(removed_mm3(&app), Some(one));
    app.finish_live_preview(PATIENCE);
    let four = removed_mm3(&app).expect("the newer one is there");
    assert!(
        one > 1.0 && (four / one - 16.0).abs() < 1e-3,
        "{one} {four}"
    );
    assert!(app.digest.contains('4'), "{}", app.digest);
    app.start_live_preview_now();
    assert!(!app.live_preview_runs(), "the values between are skipped");

    // Back at the value shown, nothing is calculated again; half a number keeps it as well.
    for amount in ["3", "4", ""] {
        typed(&mut app, amount);
    }
    app.start_live_preview_now();
    assert!(!app.live_preview_runs());
    assert!(matches!(app.exact.live.state(), LivePreviewState::Ready));
    assert_eq!(app.canonical_digest(), before);
}

#[test]
fn a_value_that_cannot_be_built_shows_the_part_as_it_is_until_another_one_is_ready() {
    let mut app = chamfered_box();
    app.wait_for_live_preview();
    let one = removed_mm3(&app).expect("the chamfer is shown");
    for _ in 0..2 {
        typed(&mut app, "500");
        app.wait_for_live_preview();
        let LivePreviewState::Refused(refusal) = app.exact.live.state() else {
            panic!("{:?}", app.exact.live.state());
        };
        assert!(app.digest.contains(refusal.reason_text()), "{}", app.digest);
        assert!(removed_mm3(&app).is_none());

        typed(&mut app, "1");
        app.wait_for_live_preview();
        assert!((removed_mm3(&app).unwrap() - one).abs() < 1e-6);
    }
}

/// Enter shows the value once more before it asks for its solid; the refusal and what it said
/// about the clicks waiting behind it stay.
#[test]
fn a_refused_confirmation_is_not_calculated_again_for_the_preview() {
    let mut app = chamfered_box();
    app.value_box.input = "500".into();
    assert!(!app.apply_value_and_wait());
    let refused = app.digest.clone();
    assert!(refused.contains("mm"), "{refused}");
    app.digest.push_str(" and more");
    app.start_live_preview_now();
    assert!(!app.live_preview_runs());
    assert!(matches!(
        app.exact.live.state(),
        LivePreviewState::Refused(_)
    ));
    assert_eq!(app.digest, format!("{refused} and more"));
}

/// The solid that arrives while the user reads why a click took nothing says nothing of itself.
#[test]
fn the_solid_that_arrives_leaves_the_answer_to_a_refused_click() {
    let mut app = chamfered_box();
    let refused = app.catalog.text("error-finish-other-part");
    for wait in ["asked", "calculated"] {
        if wait == "calculated" {
            typed(&mut app, "2");
            app.start_live_preview_now();
            assert_eq!(app.digest, app.catalog.text("status-exact-calculating"));
        }
        app.digest.clone_from(&refused);
        app.wait_for_live_preview();
        assert!(removed_mm3(&app).is_some());
        assert_eq!(app.digest, refused, "{wait}");
    }
    // A value that cannot be built is said all the same.
    typed(&mut app, "500");
    app.digest.clone_from(&refused);
    app.wait_for_live_preview();
    assert!(app.digest.contains("mm"), "{}", app.digest);
}

/// Esc takes the confirmation back; what is calculated is the solid of the preview, and it is
/// not calculated again.
#[test]
fn a_confirmation_taken_back_goes_on_calculating_for_the_preview() {
    let mut app = chamfered_box();
    assert!(!app.apply_value_input());
    assert!(app.confirmation_running());
    let undo = app.undo_step_count();
    assert!(app.cancel_confirmation());
    let cancelled = app.catalog.text("digest-exact-calculation-cancelled");
    assert!(app.live_preview_runs(), "the same evaluation goes on");
    app.start_live_preview_now();
    assert_eq!(app.digest, cancelled);
    app.finish_live_preview(PATIENCE);
    assert!(removed_mm3(&app).expect("the solid is shown") > 1.0);
    assert_ne!(app.digest, cancelled);
    app.start_live_preview_now();
    assert!(!app.live_preview_runs(), "once is enough");
    assert_eq!(app.undo_step_count(), undo);
    // Enter has nothing left to wait for.
    assert!(app.apply_value_input(), "{}", app.digest);
    assert_eq!(app.undo_step_count(), undo + 1);
}

/// The preview said "not applied" of a value that Enter then applied unchecked.
#[test]
fn without_an_answer_of_the_worker_the_preview_and_enter_refuse_alike() {
    let mut app = chamfered_box();
    app.exact.worker_path = Some(std::env::temp_dir().join("no-such-exact-worker.exe"));
    let before = app.canonical_digest();
    app.wait_for_live_preview();
    let reason = app.catalog.text("error-exact-no-result");
    assert!(app.digest.contains(&reason), "{}", app.digest);
    app.digest.clear();
    assert!(!app.apply_value_and_wait());
    assert!(app.digest.contains(&reason), "{}", app.digest);
    assert_eq!(app.canonical_digest(), before);
}

/// Without a worker nothing is previewed, and the status line does not say it is.
#[test]
fn without_a_worker_the_status_says_that_the_value_is_applied_unchecked() {
    let mut app = chamfered_box();
    app.exact.worker_path = None;
    typed(&mut app, "2");
    let said = (app.catalog).format(
        "digest-general-finish-unchecked",
        &BTreeMap::from([("amount", format_height(2.0))]),
    );
    assert_eq!(app.digest, said);
    app.wait_for_live_preview();
    assert_eq!(app.digest, said);
    assert!(app.apply_value_input(), "{}", app.digest);
}

#[test]
fn an_edit_of_the_document_ends_the_preview_over_the_one_before() {
    let mut app = chamfered_box();
    app.wait_for_live_preview();
    assert!(removed_mm3(&app).is_some());
    app.document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::RenameEntity {
            id: OccurrenceId(1),
            name: "renamed".into(),
        }]))
        .unwrap();
    assert!(removed_mm3(&app).is_none());
}

const VIEWPORT: Rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(800.0, 600.0));

/// The overlay of the solid previewed was worked out in every frame it was pointed at.
#[test]
fn the_overlay_of_the_solid_is_worked_out_once_and_goes_with_the_preview() {
    let mut app = chamfered_box();
    app.wait_for_live_preview();
    app.enable_headless_instanced_scene();
    let overlays = |app: &KetchupApp| {
        let overlays = app.render.occurrence_overlays.borrow();
        (overlays.builds(), overlays.resident_bytes())
    };
    app.hover.target = app.selection.primary.clone();
    app.project_viewport_scene(VIEWPORT, false);
    let first = overlays(&app);
    assert!(first.1 > 0);
    app.project_viewport_scene(VIEWPORT, false);
    assert_eq!(overlays(&app), first);

    app.tool_preview.close::<GeneralFinishPreview>();
    app.clear_selection();
    app.hover.target = None;
    app.project_viewport_scene(VIEWPORT, false);
    assert_eq!(overlays(&app), (first.0, 0));
}

/// A copy outside the group open stays dimmed while its part is previewed.
#[test]
fn a_copy_out_of_reach_stays_dimmed_with_the_solid_previewed() {
    let mut app = chamfered_box();
    app.selection.clear();
    app.tool_preview.close::<GeneralFinishPreview>();
    let far = Transform::from_translation(200.0, 0.0, 0.0).unwrap();
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateGroup {
                id: GroupId(1),
                name: "open".into(),
                transform: Transform::identity(),
                parent: None,
            },
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(2),
                definition_id: TEST_PRISM_DEFINITION,
                name: "copy".into(),
                transform: far,
                parent: Some(GroupId(1)),
                tags: Default::default(),
                visible: true,
            },
        ]))
        .unwrap();
    app.rebind_exact_results(&app.document.current());
    app.enable_headless_instanced_scene();
    app.selection.edit_context = vec![EditContext::Group(GroupId(1))];
    let dimmed = |app: &mut KetchupApp| {
        let context = egui::Context::default();
        let output = context.run(egui::RawInput::default(), |context| {
            let faces = app.project_viewport_scene(VIEWPORT, false).feedback_faces;
            let layer = egui::LayerId::background();
            app.paint_face_feedback(&context.layer_painter(layer), faces.iter());
        });
        let grey = Color32::from_rgba_unmultiplied(190, 195, 205, 95);
        crate::viewport_feedback::output_has_fill(&output.shapes, &[], |fill| fill == grey)
    };
    assert!(dimmed(&mut app), "before");
    let edge = TopologicalPickLocator {
        instance_path: InstancePath::root(OccurrenceId(2)),
        producer_feature_id: FeatureId(2),
        kind: TopologicalElementKind::Edge,
        ordinal: 1,
    };
    assert!(app.prepare_general_finish(edge, GeneralFinishKind::Chamfer, 1.0));
    app.wait_for_live_preview();
    assert!(removed_mm3(&app).is_some(), "{}", app.digest);
    assert!(dimmed(&mut app), "with the solid shown");
}

/// Offset, a pattern and other tools close or replace the preview of the tool before them
/// without knowing of its solid.
#[test]
fn the_solid_goes_with_the_preview_it_was_asked_for() {
    let mut app = picked_prism();
    moved(&mut app, "2");
    app.wait_for_live_preview();
    assert!((shown_height(&app).unwrap() - 14.0).abs() < 1e-6);
    moved(&mut app, "3");
    app.start_live_preview_now();
    assert!(app.live_preview_runs());
    app.tool_preview.close::<EphemeralBoxPreview>();
    assert!(shown_height(&app).is_none());
    app.start_live_preview_now();
    assert!(app.live_preview_is_idle() && !app.live_preview_runs());
}

/// Lowest and highest point of what the GPU scene draws.
fn drawn_height(plan: &InstancedRenderPlan) -> [f32; 2] {
    let [batch] = plan.batches() else {
        panic!("one part is drawn once: {}", plan.batches().len())
    };
    (batch.geometry.edge_segments().flatten())
        .fold([f32::MAX, f32::MIN], |[low, high], [_, _, z]| {
            [low.min(z), high.max(z)]
        })
}

#[test]
fn the_gpu_scene_draws_the_previewed_solid_and_the_committed_one_after_it() {
    const VIEWPORT: Rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(1000.0, 700.0));
    let mut app = picked_prism();
    app.enable_headless_instanced_scene();
    let scene = |app: &mut KetchupApp| {
        app.project_viewport_scene(VIEWPORT, false)
            .scene_plan
            .expect("the GPU draws the scene")
    };
    let committed = scene(&mut app);
    let [low, high] = drawn_height(&committed);
    assert!((high - low - 12.0).abs() < 1e-4);

    moved(&mut app, "3");
    app.start_live_preview_now();
    assert!(app.live_preview_runs());
    assert!(
        Arc::ptr_eq(&scene(&mut app), &committed),
        "beside the swept face, the part as it is"
    );

    app.wait_for_live_preview();
    let builds = app.render.cache.stats().geometry_builds;
    let previewed = scene(&mut app);
    let [low, high] = drawn_height(&previewed);
    assert!((high - low - 15.0).abs() < 1e-4, "{low} to {high}");
    assert!(Arc::ptr_eq(&scene(&mut app), &previewed), "built once");
    assert_eq!(app.render.cache.stats().geometry_builds, builds + 1);

    app.cancel_preview();
    assert!(Arc::ptr_eq(&scene(&mut app), &committed));
}
