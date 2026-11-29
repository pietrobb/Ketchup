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
        app.exact
            .results
            .render_values(&moved)
            .into_iter()
            .next()
            .is_some(),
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
    let package = app
        .exact
        .results
        .render_values(&moved)
        .into_iter()
        .next()
        .unwrap();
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
