//! An exact part's overlay is kept while the camera, the viewport and its exact
//! result stand still, is worked out again when any of them changes, and is
//! always the overlay worked out from scratch.

use super::*;

type Face = (SelectionId, Vec<Pos2>, Color32, u64);

const VIEWPORT: Rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(800.0, 600.0));

fn app_with_exact_box() -> KetchupApp {
    let mut app = KetchupApp::new();
    let snapshot = app.document.current();
    let package = Arc::new(current_box_package(&app));
    app.exact.results.clear();
    app.exact
        .results
        .insert_current(&snapshot, package)
        .unwrap();
    app.rebuild_render_plan(&snapshot);
    app
}

fn face(face: ProjectedFace) -> Face {
    (
        face.selection,
        face.polygon.points().to_vec(),
        face.color,
        face.depth.to_bits(),
    )
}

fn faces(app: &mut KetchupApp, rect: Rect) -> Vec<Face> {
    app.projected_faces_and_edges(rect)
        .0
        .into_iter()
        .map(face)
        .collect()
}

fn builds(app: &KetchupApp) -> usize {
    app.render.occurrence_overlays.borrow().builds()
}

/// The faces shown from what is kept, checked against those worked out with
/// nothing kept.
fn shown_and_checked(app: &mut KetchupApp, rect: Rect, what: &str) -> Vec<Face> {
    let shown = faces(app, rect);
    app.render.occurrence_overlays.borrow_mut().clear();
    app.render.projected_overlay_edges.borrow_mut().clear();
    assert_eq!(shown, faces(app, rect), "{what}: as worked out afresh");
    shown
}

/// `what` changed: the next frame works the overlay out once more.
fn worked_out_again(app: &mut KetchupApp, rect: Rect, what: &str) -> Vec<Face> {
    let before = builds(app);
    let shown = shown_and_checked(app, rect, what);
    assert_eq!(builds(app), before + 2, "{what}: worked out again");
    shown
}

#[test]
fn large_selection_colors_only_selected_instances_and_reuses_the_plan_during_motion() {
    let mut app = KetchupApp::new();
    let commands = (2..=41)
        .map(|i| CanonicalCommand::CreateOccurrence {
            id: OccurrenceId(i),
            definition_id: INITIAL_BOX_DEFINITION,
            name: format!("copy {i}"),
            transform: Transform::from_translation(i as f64 * 240.0, 0.0, 0.0).unwrap(),
            parent: None,
            tags: Default::default(),
            visible: true,
        })
        .collect();
    app.document
        .apply_batch(&CommandBatch::new(commands))
        .unwrap();
    let snapshot = app.document.current();
    let package = Arc::new(current_box_package(&app));
    app.exact.results.clear();
    app.exact
        .results
        .insert_current(&snapshot, package)
        .unwrap();
    app.render.wgpu_target_format = Some(wgpu::TextureFormat::Rgba8Unorm);
    app.rebuild_render_plan(&snapshot);
    let base = app
        .project_viewport_scene(VIEWPORT, false)
        .scene_plan
        .unwrap();
    app.selection.occurrences = (2..=41)
        .map(|id| InstancePath::root(OccurrenceId(id)))
        .collect();
    let before = builds(&app);
    let selected = app
        .project_viewport_scene(VIEWPORT, false)
        .scene_plan
        .unwrap();
    assert_eq!(builds(&app), before, "no per-instance CPU overlays");
    let batch = &selected.batches()[0];
    assert!(Arc::ptr_eq(&batch.geometry, &base.batches()[0].geometry));
    assert_eq!(batch.instances.len(), 41);
    for (instance, original) in batch.instances.iter().zip(&base.batches()[0].instances) {
        assert_eq!(
            instance.color,
            if instance.transform[3] == 0.0 {
                original.color
            } else {
                Some([240, 78, 35])
            }
        );
    }
    app.camera.yaw += 0.1;
    assert!(Arc::ptr_eq(
        &selected,
        &app.project_viewport_scene(VIEWPORT, true)
            .scene_plan
            .unwrap()
    ));
    app.clear_selection();
    assert!(Arc::ptr_eq(
        &base,
        &app.project_viewport_scene(VIEWPORT, false)
            .scene_plan
            .unwrap()
    ));
}

#[test]
fn a_still_frame_paints_the_kept_overlay() {
    let mut app = app_with_exact_box();
    let first = faces(&mut app, VIEWPORT);
    assert!(!first.is_empty());
    assert_eq!(builds(&app), 1);
    assert_eq!(faces(&mut app, VIEWPORT), first);
    assert_eq!(builds(&app), 1, "nothing changed: kept");
    shown_and_checked(&mut app, VIEWPORT, "still frame");
}

#[test]
fn camera_viewport_edit_and_rebind_work_the_overlay_out_again() {
    let mut app = app_with_exact_box();
    let first = shown_and_checked(&mut app, VIEWPORT, "first frame");

    app.camera.yaw += 0.3;
    let turned = worked_out_again(&mut app, VIEWPORT, "turned camera");
    assert_ne!(turned, first);

    app.camera.pan += Vec2::new(25.0, -10.0);
    let panned = worked_out_again(&mut app, VIEWPORT, "panned camera");
    assert_ne!(panned, turned);

    let resized = Rect::from_min_max(Pos2::ZERO, Pos2::new(1000.0, 700.0));
    let wider = worked_out_again(&mut app, resized, "resized viewport");
    assert_ne!(wider, panned);

    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceTransform {
                id: OccurrenceId(1),
                transform: Transform::from_translation(10.0, -5.0, 3.0).unwrap(),
            },
        ]))
        .unwrap();
    let moved = worked_out_again(&mut app, resized, "moved part");
    assert_ne!(moved, wider);

    // Hidden and shown again: the same part and placement, rebound to a
    // later revision.
    for visible in [false, true] {
        app.document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::SetOccurrenceVisibility {
                    id: OccurrenceId(1),
                    visible,
                },
            ]))
            .unwrap();
    }
    let rebound = worked_out_again(&mut app, resized, "rebound part");
    assert_eq!(rebound, moved, "the rebound part looks the same");
}

#[test]
fn a_hovered_face_is_painted_from_the_kept_overlay() {
    let mut app = app_with_exact_box();
    let target = faces(&mut app, VIEWPORT)[0].0.clone();
    app.enable_headless_instanced_scene();
    app.hover.target = Some(target.clone());
    let feedback = |app: &mut KetchupApp| {
        app.project_viewport_scene(VIEWPORT, false)
            .feedback_faces
            .into_iter()
            .map(face)
            .collect::<Vec<_>>()
    };
    let hovered = feedback(&mut app);
    assert!(!hovered.is_empty());
    assert!(
        hovered.iter().all(|face| face.0 == target),
        "only the hovered face"
    );
    let before = builds(&app);
    assert_eq!(feedback(&mut app), hovered);
    assert_eq!(builds(&app), before, "the hover frame keeps the overlay");
    app.render.occurrence_overlays.borrow_mut().clear();
    app.render.projected_overlay_edges.borrow_mut().clear();
    assert_eq!(feedback(&mut app), hovered, "as worked out afresh");
}

/// The frame right after an edited part's exact result is published works no
/// overlay of it out here when another thread does: it paints none of the
/// part's overlay, nor edges of its earlier result, and once the overlay has
/// arrived paints it and its edges as worked out here.
#[test]
fn after_a_publish_a_large_part_s_overlay_is_painted_once_it_arrives() {
    let mut app = app_with_exact_box();
    let target = faces(&mut app, VIEWPORT)[0].0.clone();
    app.enable_headless_instanced_scene();
    let shown = |app: &mut KetchupApp| {
        app.hover.target = Some(target.clone());
        let scene = app.project_viewport_scene(VIEWPORT, false);
        let edges = scene
            .edges
            .into_iter()
            .filter(|edge| {
                edge.selection.definition_id == target.definition_id
                    && edge.selection.instance_path == target.instance_path
            })
            .map(|edge| (edge.selection, edge.points, edge.depth.to_bits()))
            .collect::<Vec<_>>();
        let faces = scene
            .feedback_faces
            .into_iter()
            .map(face)
            .collect::<Vec<_>>();
        (faces, edges)
    };
    let before_edit = shown(&mut app);
    assert!(!before_edit.0.is_empty() && !before_edit.1.is_empty());
    app.render
        .occurrence_overlays
        .borrow_mut()
        .build_all_elsewhere();

    // An edit, and its exact result published.
    for visible in [false, true] {
        app.document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::SetOccurrenceVisibility {
                    id: OccurrenceId(1),
                    visible,
                },
            ]))
            .unwrap();
    }
    let snapshot = app.document.current();
    let package = Arc::new(current_box_package(&app));
    app.exact.results.clear();
    app.exact
        .results
        .insert_current(&snapshot, package)
        .unwrap();
    app.rebuild_render_plan(&snapshot);

    let before = builds(&app);
    let (faces_now, edges_now) = shown(&mut app);
    assert_eq!(builds(&app), before, "no overlay worked out on this thread");
    assert!(faces_now.is_empty(), "no overlay of the part yet");
    assert!(edges_now.is_empty(), "no edges of the earlier result");
    assert!(app.render.occurrence_overlays.borrow().is_building());

    app.render
        .occurrence_overlays
        .borrow_mut()
        .wait_for_builds();
    let arrived = shown(&mut app);
    assert_eq!(builds(&app), before, "received, not worked out here");
    assert!(!app.render.occurrence_overlays.borrow().is_building());
    assert!(!arrived.0.is_empty(), "the hovered face is painted");
    assert!(!arrived.1.is_empty(), "the edges are shown");
    *app.render.occurrence_overlays.borrow_mut() = Default::default();
    app.render.projected_overlay_edges.borrow_mut().clear();
    assert_eq!(shown(&mut app), arrived, "as worked out here");
}

/// One frame of the viewport's repaint check; whether it asked for another.
/// The frame it asks for comes after a break, not at once: the window must
/// not repaint without pause while another thread works.
fn asks_for_repaint(app: &KetchupApp, ctx: &egui::Context) -> bool {
    let frame: egui::FullOutput = ctx.run(egui::RawInput::default(), |ctx| {
        app.repaint_for_pending_overlays(ctx)
    });
    let asked = ctx.has_requested_repaint();
    if asked {
        let delay = frame.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert!(
            delay > std::time::Duration::ZERO,
            "asks for the next frame at once"
        );
    }
    asked
}

/// The hover leaves a large part while its overlay or its overlay edges are
/// worked out elsewhere: once they have arrived, no more repaints are asked
/// for, though no frame paints the part any more.
#[test]
fn the_repaints_stop_when_an_overlay_nobody_paints_any_more_arrives() {
    let ctx = egui::Context::default();
    // A new context asks for more passes at startup of its own.
    for _ in 0..3 {
        let _startup: egui::FullOutput = ctx.run(egui::RawInput::default(), |_| {});
    }
    for elsewhere in ["overlay", "overlay edges"] {
        let mut app = app_with_exact_box();
        let target = faces(&mut app, VIEWPORT)[0].0.clone();
        app.enable_headless_instanced_scene();
        assert!(
            !asks_for_repaint(&app, &ctx),
            "{elsewhere}: nothing awaited"
        );
        *app.render.occurrence_overlays.borrow_mut() = Default::default();
        app.render.projected_overlay_edges.borrow_mut().clear();
        if elsewhere == "overlay" {
            app.render
                .occurrence_overlays
                .borrow_mut()
                .build_all_elsewhere();
        } else {
            app.render
                .projected_overlay_edges
                .borrow_mut()
                .project_all_elsewhere();
        }
        // However soon the other thread is done, no frame receives its
        // result before the pointer has left.
        app.render.occurrence_overlays.borrow_mut().hold_builds();
        app.render
            .projected_overlay_edges
            .borrow_mut()
            .hold_projections();

        app.hover.target = Some(target.clone());
        app.project_viewport_scene(VIEWPORT, false);
        assert!(
            app.render.occurrence_overlays.borrow().is_building()
                || app.render.projected_overlay_edges.borrow().is_projecting(),
            "{elsewhere}: worked out elsewhere"
        );
        assert!(asks_for_repaint(&app, &ctx), "{elsewhere}: awaited");

        // The pointer leaves the part before it arrives: no frame asks for it.
        app.hover.target = None;
        app.render
            .occurrence_overlays
            .borrow_mut()
            .let_builds_finish();
        app.render
            .projected_overlay_edges
            .borrow_mut()
            .let_projections_finish();
        assert!(
            asks_for_repaint(&app, &ctx),
            "{elsewhere}: the frame that receives it"
        );
        assert!(!app.render.occurrence_overlays.borrow().is_building());
        assert!(!app.render.projected_overlay_edges.borrow().is_projecting());
        for frame in 0..3 {
            assert!(
                !asks_for_repaint(&app, &ctx),
                "{elsewhere}: stays idle, frame {frame}"
            );
        }
    }
}
