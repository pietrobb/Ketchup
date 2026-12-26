use super::*;

fn viewport() -> Rect {
    Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))
}

#[test]
fn own_polygon_snap_is_shared_by_hover_rectangle_and_point_input() {
    for points in [
        vec![[0.0, 0.0], [80.0, 0.0], [80.0, 60.0], [0.0, 60.0]],
        vec![[0.0, 0.0], [80.0, 0.0], [25.0, 60.0]],
    ] {
        let mut app = KetchupApp::new();
        app.new_document();
        let origin = Vec3::new(30.0, 25.0, 0.0);
        let corner = origin + Vec3::new(points[2][0], points[2][1], 0.0);
        assert!(app.create_profile_at(origin, points));
        let rect = viewport();
        for (point, kind) in [
            (corner, SnapKind::Endpoint),
            (
                (origin + Vec3::new(80.0, 0.0, 0.0) + corner) * 0.5,
                SnapKind::Midpoint,
            ),
        ] {
            let pointer = app.project(point, rect) + Vec2::new(2.0, 1.0);
            for tool in [
                ActiveTool::Rectangle,
                ActiveTool::Line,
                ActiveTool::Circle,
                ActiveTool::Arc,
            ] {
                app.active_tool = tool;
                app.update_viewport_inference(Some(pointer), rect);
                assert_eq!(app.hovered_snap_kind(), Some(kind), "{tool:?} {point:?}");
                assert_eq!(app.hovered_snap_position(), Some(point));
                let input = if tool == ActiveTool::Rectangle {
                    app.drawing_input_point(pointer, rect)
                } else {
                    app.viewport_point_at_screen(pointer, rect, 0.0)
                };
                assert_eq!(input, Some(point), "hover must equal input");
            }
        }
    }
}

#[test]
fn rectangle_acquires_world_axis_away_from_origin() {
    let mut app = KetchupApp::new();
    app.new_document();
    app.active_tool = ActiveTool::Rectangle;
    let rect = viewport();
    for point in [Vec3::new(110.0, 0.0, 0.0), Vec3::new(0.0, 110.0, 0.0)] {
        let pointer = app.project(point, rect) + Vec2::new(2.0, 1.0);
        let actual = app.drawing_input_point(pointer, rect).unwrap();
        assert!(
            actual.x.abs() < 1e-8 || actual.y.abs() < 1e-8,
            "axis input {actual:?}"
        );
        assert!(actual.distance(point) < 5.0);
    }
    for plane in [PrincipalPlane::Xy, PrincipalPlane::Xz, PrincipalPlane::Yz] {
        let frame = WorkplaneFrame::principal(plane);
        let d = frame.y_axis;
        let point = Vec3::new(d[0], d[1], d[2]) * 110.0;
        let pointer = app.project(point, rect) + Vec2::new(2.0, 1.0);
        let (actual, axis) = app
            .datum_snap_at_screen(pointer, rect, Some(frame))
            .unwrap();
        assert!(axis.is_some());
        assert!(drawing_plane::point_in_frame(actual, frame));
        assert!(cross(actual, point).length() < 1e-7);
    }
    app.active_tool = ActiveTool::Line;
    let z_pointer = app.project(Vec3::new(0.0, 0.0, 110.0), rect) + Vec2::new(2.0, 1.0);
    let on_z = app.viewport_point_at_screen(z_pointer, rect, 0.0).unwrap();
    assert!(on_z.x.abs() < 1e-8 && on_z.y.abs() < 1e-8 && (on_z.z - 110.0).abs() < 5.0);
    app.face_workflow.set_snaps_enabled(false);
    assert!(
        app.datum_snap_at_screen(app.project(Vec3::new(100.0, 0.0, 0.0), rect), rect, None)
            .is_none()
    );
}

#[test]
fn generic_snap_cache_follows_transform_visibility_and_history() {
    let mut app = KetchupApp::new();
    app.new_document();
    assert!(app.create_profile_at(Vec3::ZERO, vec![[0.0, 0.0], [80.0, 0.0], [25.0, 60.0]]));
    let rect = viewport();
    let corner = Vec3::new(25.0, 60.0, 0.0);
    let check = |app: &KetchupApp, p: Vec3| {
        app.scene_snap_at_screen(app.project(p, rect), rect, 8.0, None)
            .unwrap()
            .position_mm
    };
    assert_eq!(check(&app, corner), corner);
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceTransform {
                id: OccurrenceId(1),
                transform: Transform::from_translation(40.0, 20.0, 15.0).unwrap(),
            },
        ]))
        .unwrap();
    let moved = corner + Vec3::new(40.0, 20.0, 15.0);
    assert_eq!(check(&app, moved), moved);
    app.document.undo().unwrap();
    assert_eq!(check(&app, corner), corner);
    app.document.redo().unwrap();
    assert_eq!(check(&app, moved), moved);
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceVisibility {
                id: OccurrenceId(1),
                visible: false,
            },
        ]))
        .unwrap();
    assert!(
        app.scene_snap_at_screen(app.project(moved, rect), rect, 8.0, None)
            .is_none()
    );
    app.document.undo().unwrap();
    assert_eq!(check(&app, moved), moved);
}

#[test]
fn exact_prism_uses_native_edges_not_bounding_box_or_triangle_diagonals() {
    let mut app = planar_push_pull::tests::prism(
        &[[0.0, 0.0], [80.0, 0.0], [25.0, 60.0]],
        Transform::identity(),
    );
    let rect = viewport();
    app.active_tool = ActiveTool::Rectangle;
    for (point, kind) in [
        (Vec3::new(25.0, 60.0, 12.0), SnapKind::Endpoint),
        (Vec3::new(52.5, 30.0, 12.0), SnapKind::Midpoint),
    ] {
        let pointer = app.project(point, rect) + Vec2::new(2.0, 1.0);
        let snap = app.drawing_snap_at_screen(pointer, rect).unwrap();
        assert_eq!(snap.kind, kind);
        assert!(snap.position_mm.distance(point) < 1e-7);
        assert!(
            app.drawing_input_point(pointer, rect)
                .unwrap()
                .distance(point)
                < 1e-7
        );
    }
    let phantom = Vec3::new(80.0, 60.0, 12.0);
    assert!(
        app.scene_snap_at_screen(app.project(phantom, rect), rect, 8.0, None)
            .is_none()
    );
}

#[test]
fn curve_tessellation_never_becomes_endpoint_or_midpoint_and_center_survives_extrusion() {
    let mut app = KetchupApp::new();
    app.new_document();
    let center = Vec3::new(50.0, 40.0, 0.0);
    assert!(app.complete_circle(center, 25.0, Vec3::new(1.0, 0.0, 0.0)));
    let snapshot = app.document.current();
    let profile = snapshot.features().last().unwrap();
    app.document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::CreateFeature {
            id: FeatureId(100),
            definition_id: profile.definition_id(),
            name: "Extrude".into(),
            kind: FeatureKind::extrusion(profile.id(), Dimension::new("15", 15.0).unwrap()),
        }]))
        .unwrap();
    let rect = viewport();
    app.active_tool = ActiveTool::Rectangle;
    for z in [0.0, 15.0] {
        let c = center + Vec3::new(0.0, 0.0, z);
        let f = WorkplaneFrame::principal(PrincipalPlane::Xy).offset(z);
        let snap = app
            .scene_snap_at_screen(app.project(c, rect), rect, 8.0, Some(f))
            .unwrap();
        assert_eq!(snap.kind, SnapKind::Center);
        assert!(snap.position_mm.distance(c) < 1e-7);
        let angle = 0.31_f64;
        let p = c + Vec3::new(25.0 * angle.cos(), 25.0 * angle.sin(), 0.0);
        let snap = app
            .scene_snap_at_screen(app.project(p, rect), rect, 8.0, Some(f))
            .unwrap();
        assert_eq!(snap.kind, SnapKind::Edge);
        assert!(
            (snap.position_mm.distance(c) - 25.0).abs() < 1e-8,
            "circle snap must not lie on a tessellation chord"
        );
    }
}

/// The Circle tool and a program draw a circle as two arcs, and the exact solid has them as
/// two edges: a snap on one is on the arc too, not on the line the mesh makes of it. So is
/// one on a hole in it, which lies within the bounds of those edges.
#[test]
fn an_arc_of_an_exact_solid_is_snapped_to_as_an_arc() {
    let mut app = KetchupApp::new();
    let source = ketchup_model::document::RuleProgramSource {
        variants: Default::default(),
        file_name: "disc.star".into(),
        source: "extrude('disc', profile=[('a', (25, 0), (-25, 0), {'center': (0, 0)}), \
                 ('b', (-25, 0), (25, 0), {'center': (0, 0)})], distance=15)\n\
                 hole('disc', 'end', world=(0, 0, 15), diameter=18, depth=15)"
            .into(),
        overrides: BTreeMap::new(),
    };
    app.apply_program_source(source, true).unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let rect = viewport();
    app.active_tool = ActiveTool::Rectangle;
    let frame = WorkplaneFrame::principal(PrincipalPlane::Xy).offset(15.0);
    for (angle, radius) in [0.31_f64, 1.27, 2.9, 4.03, 5.5]
        .into_iter()
        .flat_map(|angle| [(angle, 25.0), (angle, 9.0)])
    {
        let at = Vec3::new(radius * angle.cos(), radius * angle.sin(), 15.0);
        let snap = app
            .scene_snap_at_screen(app.project(at, rect), rect, 8.0, Some(frame))
            .unwrap();
        assert_eq!(snap.kind, SnapKind::Edge);
        let away = snap.position_mm.x.hypot(snap.position_mm.y);
        assert!((away - radius).abs() < 1e-9, "{angle}: {away}");
        // And is that edge, not a piece of the mesh of its own.
        assert!(matches!(
            snap.reference.element,
            ElementId::TopologicalEdge { .. }
        ));
    }
}

#[test]
fn suppressed_extrusion_does_not_offer_phantom_snap_points() {
    let mut app = KetchupApp::new();
    app.new_document();
    assert!(app.create_profile_at(Vec3::ZERO, vec![[30.0, 25.0], [110.0, 25.0], [55.0, 85.0]],));
    let snapshot = app.document.current();
    let profile = snapshot.features().last().unwrap();
    let definition_id = profile.definition_id();
    app.document
        .apply_batch(&CommandBatch::new(vec![CanonicalCommand::CreateFeature {
            id: FeatureId(100),
            definition_id,
            name: "Extrusion to suppress".into(),
            kind: FeatureKind::extrusion(profile.id(), Dimension::new("150", 150.0).unwrap()),
        }]))
        .unwrap();
    let rect = viewport();
    let top = Vec3::new(55.0, 85.0, 150.0);
    let bottom = Vec3::new(55.0, 85.0, 0.0);
    let snap = |app: &KetchupApp, point: Vec3| {
        app.scene_snap_at_screen(
            app.project(point, rect),
            rect,
            8.0,
            Some(WorkplaneFrame::principal(PrincipalPlane::Xy).offset(point.z)),
        )
    };
    assert_eq!(snap(&app, top).unwrap().position_mm, top);
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetBodyFeatureSuppression {
                definition_id,
                body_id: BodyId(1),
                suppressed_feature_ids: vec![FeatureId(100)],
            },
        ]))
        .unwrap();
    assert!(app.document.current().feature_is_suppressed(FeatureId(100)));
    assert!(
        snap(&app, top).is_none(),
        "suppressed extrusion still snaps"
    );
    assert_eq!(snap(&app, bottom).unwrap().position_mm, bottom);
    app.document.undo().unwrap();
    assert_eq!(snap(&app, top).unwrap().position_mm, top);
    app.document.redo().unwrap();
    assert!(snap(&app, top).is_none());
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetBodyFeatureSuppression {
                definition_id,
                body_id: BodyId(1),
                suppressed_feature_ids: vec![profile.id(), FeatureId(100)],
            },
        ]))
        .unwrap();
    assert!(
        snap(&app, bottom).is_none(),
        "fully suppressed body still snaps"
    );
    app.document.undo().unwrap();
    assert_eq!(snap(&app, bottom).unwrap().position_mm, bottom);
}

#[test]
fn grouped_snap_search_finds_what_a_full_scan_finds() {
    let mut app = KetchupApp::new();
    app.new_document();
    for i in 0..24 {
        let origin = Vec3::new(f64::from(i % 6) * 70.0, f64::from(i / 6) * 55.0, 0.0);
        let points = if i % 2 == 0 {
            vec![[0.0, 0.0], [50.0, 0.0], [50.0, 35.0], [0.0, 35.0]]
        } else {
            vec![[0.0, 0.0], [45.0, 5.0], [20.0, 40.0]]
        };
        assert!(app.create_profile_at(origin, points));
    }
    for (x, y, radius) in [
        (150.0, 110.0, 30.0),
        (60.0, 190.0, 12.0),
        (330.0, 40.0, 20.0),
    ] {
        assert!(app.complete_circle(Vec3::new(x, y, 0.0), radius, Vec3::new(1.0, 0.0, 0.0)));
    }
    let rect = viewport();
    let pointers: Vec<_> = (0..80)
        .flat_map(|x| (0..60).map(move |y| Pos2::new(x as f32 * 15.0, y as f32 * 15.0)))
        .collect();
    let snaps = |app: &KetchupApp| -> Vec<_> {
        pointers
            .iter()
            .map(|pointer| app.scene_snap_at_screen(*pointer, rect, 8.0, None))
            .collect()
    };
    // Default view, a turned parallel view and a close perspective
    // view where some group boxes reach behind the eye.
    for (projection, yaw, pitch, distance) in [
        (None, None, None, None),
        (Some(ProjectionMode::Parallel), Some(0.7), Some(0.4), None),
        (
            Some(ProjectionMode::Perspective),
            Some(-0.3),
            Some(0.2),
            Some(60.0),
        ),
    ] {
        if let Some(projection) = projection {
            app.camera.projection_mode = projection;
        }
        app.camera.yaw = yaw.unwrap_or(app.camera.yaw);
        app.camera.pitch = pitch.unwrap_or(app.camera.pitch);
        app.camera.distance_mm = distance.unwrap_or(app.camera.distance_mm);
        app.regroup_scene_snaps(scene_snapping::SNAP_GROUP_SIZE);
        let grouped = snaps(&app);
        app.regroup_scene_snaps(usize::MAX);
        let full = snaps(&app);
        assert!(
            full.iter().filter(|snap| snap.is_some()).count() > 50,
            "the views must reach many snaps"
        );
        for ((pointer, grouped), full) in pointers.iter().zip(&grouped).zip(&full) {
            assert_eq!(grouped, full, "{projection:?} at {pointer:?}");
        }
    }
}

#[test]
fn one_search_for_two_tolerances_finds_what_two_searches_find() {
    let mut app = KetchupApp::new();
    app.new_document();
    for i in 0..12 {
        let origin = Vec3::new(f64::from(i % 4) * 70.0, f64::from(i / 4) * 55.0, 0.0);
        assert!(app.create_profile_at(
            origin,
            vec![[0.0, 0.0], [50.0, 0.0], [50.0, 35.0], [0.0, 35.0]]
        ));
    }
    assert!(app.complete_circle(Vec3::new(150.0, 110.0, 0.0), 30.0, Vec3::new(1.0, 0.0, 0.0)));
    let rect = viewport();
    let pointers: Vec<_> = (0..120)
        .flat_map(|x| (0..90).map(move |y| Pos2::new(x as f32 * 10.0, y as f32 * 10.0)))
        .collect();
    // Without a held snap, and holding one so the wider locked reach counts.
    let held = pointers
        .iter()
        .find_map(|pointer| {
            app.scene_snap_at_screen(*pointer, rect, 8.0, None)
                .filter(|snap| snap.kind == SnapKind::Endpoint)
        })
        .expect("the profiles have corners on screen");
    let mut differing = 0;
    for retained in [None, Some(held)] {
        app.hover.snap = retained;
        for pointer in &pointers {
            let wide = app.scene_snap_at_screen(*pointer, rect, 12.0, None);
            let narrow = app.scene_snap_at_screen(*pointer, rect, 8.0, None);
            differing += usize::from(wide != narrow);
            assert_eq!(
                app.scene_snaps_at_screen(*pointer, rect, [12.0, 8.0], None),
                [wide, narrow],
                "at {pointer:?}"
            );
        }
    }
    assert!(differing > 50, "the tolerances must disagree somewhere");
}

#[test]
fn large_scene_builds_its_snaps_off_the_ui_thread() {
    let mut app = KetchupApp::new();
    let snapshot = app.document.current();
    let package = ketchup_model::testing::box_package(
        &snapshot,
        INITIAL_BOX_DEFINITION,
        FeatureId(2),
        "result",
        &[
            ExactFaceRole::Top,
            ExactFaceRole::Bottom,
            ExactFaceRole::LinearSide,
        ],
    )
    .expect("the default box compiles to an exact graph");
    app.exact
        .results
        .insert_current(&snapshot, Arc::new(package))
        .unwrap();
    let rect = viewport();
    let pointers: Vec<_> = (0..60)
        .flat_map(|x| (0..45).map(move |y| Pos2::new(x as f32 * 20.0, y as f32 * 20.0)))
        .collect();
    let snaps = |app: &KetchupApp| -> Vec<_> {
        pointers
            .iter()
            .map(|pointer| app.scene_snap_at_screen(*pointer, rect, 8.0, None))
            .collect()
    };
    let built_here = snaps(&app);
    assert!(
        built_here.iter().flatten().count() > 50,
        "the view must reach many snaps"
    );
    assert_eq!(app.hover.snap_parts.started(), (1, 0));

    // Every part counts as large: the rebuilt cache starts its build on
    // another thread instead of leaving it to the first hover frame.
    app.hover.background_snap_triangles = 0;
    app.hover.snap_parts.clear();
    *app.hover.projection_cache.borrow_mut() = None;
    app.refresh_interaction_projection_cache(&app.document.current());
    assert_eq!(app.hover.snap_parts.started(), (2, 1));
    if let Some(cache) = app.hover.projection_cache.borrow().as_ref() {
        cache.snap_geometry.wait_for_build();
    }
    assert_eq!(snaps(&app), built_here);
}

#[test]
fn constrained_circle_snap_uses_solved_geometry_on_yz() {
    use ketchup_geometry::sketch::{
        SketchConstraint, SketchConstraintId, SketchConstraintKind, SketchEntityId,
        SketchPointKind, SketchPointRef, SketchSpec, WorkplaneSpec,
    };
    let mut app = KetchupApp::new();
    app.new_document();
    let sketch = SketchSpec {
        workplane: FeatureId(1),
        entities: vec![SketchEntity::Circle {
            id: SketchEntityId(1),
            center_mm: [10.0, 20.0],
            radius_mm: 15.0,
        }],
        constraints: vec![SketchConstraint {
            id: SketchConstraintId(1),
            kind: SketchConstraintKind::FixedPoint {
                point: SketchPointRef {
                    entity: SketchEntityId(1),
                    point: SketchPointKind::Center,
                },
                position_mm: [40.0, 50.0],
            },
        }],
    };
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: DefinitionId(1),
                name: "YZ circle".into(),
            },
            CanonicalCommand::CreateFeature {
                id: FeatureId(1),
                definition_id: DefinitionId(1),
                name: "YZ".into(),
                kind: FeatureKind::Workplane(WorkplaneSpec::principal(PrincipalPlane::Yz)),
            },
            CanonicalCommand::CreateFeature {
                id: FeatureId(2),
                definition_id: DefinitionId(1),
                name: "Circle".into(),
                kind: FeatureKind::Sketch(sketch),
            },
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(1),
                definition_id: DefinitionId(1),
                name: "Circle".into(),
                transform: Transform::identity(),
                parent: None,
                tags: Default::default(),
                visible: true,
            },
        ]))
        .unwrap();
    let rect = viewport();
    let point = Vec3::new(0.0, 40.0, 50.0);
    let snap = app
        .scene_snap_at_screen(app.project(point, rect), rect, 8.0, None)
        .unwrap();
    assert_eq!(snap.kind, SnapKind::Center);
    assert!(snap.position_mm.distance(point) < 1e-7);
}
