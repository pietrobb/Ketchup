//! An edit that leaves a part's exact geometry alone reuses its render geometry.

use super::*;

fn plan_with_exact_box(app: &mut KetchupApp) -> Arc<renderer::InstancedRenderPlan> {
    let snapshot = app.document.current();
    let package = Arc::new(current_box_package(app));
    app.exact.results.clear();
    app.exact
        .results
        .insert_current(&snapshot, package)
        .unwrap();
    app.rebuild_render_plan(&snapshot)
}

#[test]
fn moving_a_part_reuses_its_exact_render_geometry_and_resizing_it_rebuilds() {
    let mut app = KetchupApp::new();
    let first = plan_with_exact_box(&mut app);
    assert_eq!(app.render.cache.stats().geometry_builds, 1);

    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceTransform {
                id: OccurrenceId(1),
                transform: Transform::from_translation(10.0, -5.0, 3.0).unwrap(),
            },
        ]))
        .unwrap();
    let moved = app.document.current();
    app.rebind_exact_results(&moved);
    assert!(
        app.exact.results.render_values(&moved).next().is_some(),
        "the moved part keeps its exact package"
    );
    let reused = app.rebuild_render_plan(&moved);
    assert_eq!(
        app.render.cache.stats().geometry_builds,
        1,
        "a moved part's meshes are not built again"
    );
    assert!(Arc::ptr_eq(
        &first.batches()[0].geometry,
        &reused.batches()[0].geometry
    ));
    let fresh = renderer::InstancedRenderPlan::from_snapshot(
        &moved,
        &app.exact.results,
        &mut renderer::DerivedRenderCache::default(),
    );
    assert_eq!(
        fresh.batches()[0].geometry.fingerprint(),
        reused.batches()[0].geometry.fingerprint(),
        "the reused geometry is the one built from scratch"
    );
    let package = app.exact.results.render_values(&moved).next().unwrap();
    let positions = package
        .vertices()
        .iter()
        .map(|vertex| vertex.position_mm.map(|value| value as f32))
        .collect::<Vec<_>>();
    let triangles = package
        .triangles()
        .iter()
        .map(|triangle| triangle.vertex_indices)
        .collect::<Vec<_>>();
    let roles = package
        .triangles()
        .iter()
        .map(|triangle| triangle.face_role)
        .collect::<Vec<_>>();
    assert_eq!(
        app.render.cache.exact_overlay_edges(package).as_deref(),
        Some(&renderer::feature_edge_triangles(
            &positions, &triangles, &roles
        )),
        "the overlay takes the plan's feature edges of the moved part"
    );

    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetFeatureDimension {
                id: FeatureId(2),
                dimension: Dimension::from_decimal("45").unwrap(),
            },
        ]))
        .unwrap();
    let resized = plan_with_exact_box(&mut app);
    assert_eq!(app.render.cache.stats().geometry_builds, 2);
    assert_ne!(
        first.batches()[0].geometry.fingerprint(),
        resized.batches()[0].geometry.fingerprint()
    );
}

#[test]
fn kept_overlay_edges_are_the_ones_projected_again() {
    let mut app = KetchupApp::new();
    plan_with_exact_box(&mut app);
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
    let edges = |app: &mut KetchupApp| {
        app.projected_faces_and_edges(rect)
            .1
            .into_iter()
            .map(|edge| {
                (
                    edge.selection,
                    edge.points,
                    edge.depth.to_bits(),
                    edge.dominant_axis,
                )
            })
            .collect::<Vec<_>>()
    };
    // Each frame against the same frame projected with nothing kept.
    let check = |app: &mut KetchupApp, what: &str| {
        let shown = edges(app);
        app.render.projected_overlay_edges.borrow_mut().clear();
        assert_eq!(shown, edges(app), "{what}");
        shown
    };
    let first = check(&mut app, "first frame");
    assert!(!first.is_empty());
    assert!(
        app.render.projected_overlay_edges.borrow().kept_count() > 0,
        "the box keeps its projected edges"
    );
    assert_eq!(edges(&mut app), first, "a still frame shows the kept edges");

    app.camera.yaw += 0.3;
    let turned = check(&mut app, "turned camera");
    assert_ne!(turned, first);

    app.open_section();
    let cut = check(&mut app, "section");
    assert_ne!(cut, turned);
    app.set_section(None);

    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceTransform {
                id: OccurrenceId(1),
                transform: Transform::from_translation(10.0, -5.0, 3.0).unwrap(),
            },
        ]))
        .unwrap();
    let snapshot = app.document.current();
    app.rebind_exact_results(&snapshot);
    let moved = check(&mut app, "moved part");
    assert_ne!(moved, turned);
}

/// A document that goes takes its parts' kept overlay edges along.
#[test]
fn closing_the_document_drops_its_kept_overlay_edges() {
    let mut app = KetchupApp::new();
    plan_with_exact_box(&mut app);
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
    assert!(!app.projected_faces_and_edges(rect).1.is_empty());
    assert!(app.render.projected_overlay_edges.borrow().kept_count() > 0);
    app.reset_document_presentation();
    assert_eq!(app.render.projected_overlay_edges.borrow().kept_count(), 0);
}

/// A large part's overlay edges, projected on another thread, are left out
/// until they arrive and then are the edges projected on this one.
#[test]
fn overlay_edges_projected_elsewhere_are_the_ones_projected_here() {
    let mut app = KetchupApp::new();
    plan_with_exact_box(&mut app);
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
    let edges = |app: &mut KetchupApp| {
        app.projected_faces_and_edges(rect)
            .1
            .into_iter()
            .map(|edge| {
                (
                    edge.selection,
                    edge.points,
                    edge.depth.to_bits(),
                    edge.dominant_axis,
                )
            })
            .collect::<Vec<_>>()
    };
    let here = edges(&mut app);
    assert!(!here.is_empty());
    for what in ["first frame", "section"] {
        if what == "section" {
            app.open_section();
        }
        let here = {
            app.render.projected_overlay_edges.borrow_mut().clear();
            edges(&mut app)
        };
        let mut kept = app.render.projected_overlay_edges.borrow_mut();
        kept.clear();
        kept.project_all_elsewhere();
        drop(kept);
        assert!(
            edges(&mut app).is_empty(),
            "{what}: drawn before they arrive"
        );
        assert!(app.render.projected_overlay_edges.borrow().is_projecting());
        app.render
            .projected_overlay_edges
            .borrow_mut()
            .wait_for_projections();
        assert_eq!(edges(&mut app), here, "{what}");
        assert!(!app.render.projected_overlay_edges.borrow().is_projecting());
        *app.render.projected_overlay_edges.borrow_mut() = Default::default();
    }
}
