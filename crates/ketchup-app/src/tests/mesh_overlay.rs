//! A hovered mesh body's overlay paints only the hovered face element, is
//! kept while nothing changes, and a large mesh's is worked out on another
//! thread: worked out every frame, a hovered 2.6M-triangle scan took seconds
//! a frame.

use super::*;
use crate::app::occurrence_overlay::OverlayBytes;

type Face = (SelectionId, Vec<Pos2>, Color32, u64);

const VIEWPORT: Rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(800.0, 600.0));

fn app_with_imported_sphere() -> KetchupApp {
    app_with_imported_stl(jagged_sphere_binary_stl(12, 16))
}

fn app_with_imported_stl(source: Vec<u8>) -> KetchupApp {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("jagged-sphere.stl");
    std::fs::write(&path, &source).unwrap();
    let mut app = KetchupApp::new();
    app.document = DocumentStore::new();
    let snapshot = app.document.current();
    let source_plan = ImportSourcePlan::seal(
        ImportFormat::Stl,
        path,
        source,
        ImportLengthUnit::Millimetre,
        &snapshot,
    );
    let pending = PendingStlImport {
        plan: app.prepare_stl_import_preview_plan(source_plan).unwrap(),
        review_error: None,
        invalidated: false,
    };
    assert!(
        app.import_stl_from(&pending).is_ok(),
        "{}",
        app.action_digest()
    );
    app.zoom_fit();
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

fn feedback(app: &mut KetchupApp) -> Vec<Face> {
    app.project_viewport_scene(VIEWPORT, false)
        .feedback_faces
        .into_iter()
        .map(face)
        .collect()
}

fn builds(app: &KetchupApp) -> usize {
    app.render.mesh_overlays.borrow().builds()
}

/// The CPU-filled faces, and the hover target of the first.
fn hovered_sphere() -> (KetchupApp, Vec<Face>) {
    let mut app = app_with_imported_sphere();
    let filled = app
        .projected_faces_and_edges(VIEWPORT)
        .0
        .into_iter()
        .map(face)
        .collect::<Vec<_>>();
    assert!(!filled.is_empty());
    app.enable_headless_instanced_scene();
    app.hover.target = Some(filled[0].0.clone());
    (app, filled)
}

#[test]
fn a_hovered_mesh_paints_only_the_hovered_element_from_the_kept_overlay() {
    let (mut app, filled) = hovered_sphere();
    let target = filled[0].0.clone();
    let hovered = feedback(&mut app);
    assert!(!hovered.is_empty());
    assert!(
        hovered.iter().all(|face| face.0 == target),
        "only the hovered element"
    );
    assert_eq!(
        hovered.len(),
        filled.iter().filter(|face| face.0 == target).count(),
        "as many faces as the CPU fill paints of it"
    );
    assert!(
        hovered.iter().all(|face| filled.contains(face)),
        "the same faces the CPU fill paints of it"
    );
    let before = builds(&app);
    assert_eq!(feedback(&mut app), hovered);
    assert_eq!(builds(&app), before, "the hover frame keeps the overlay");

    app.camera.yaw += 0.3;
    let turned = feedback(&mut app);
    assert_eq!(
        builds(&app),
        before + 1,
        "a turned camera works it out again"
    );
    app.render.mesh_overlays.borrow_mut().clear();
    assert_eq!(feedback(&mut app), turned, "as worked out afresh");
}

/// Review R1202ac §4: the overlay was keyed on the whole document's digest, so
/// any edit elsewhere worked a large selected mesh's overlay and edges out again.
#[test]
fn an_edit_that_leaves_the_mesh_alone_keeps_its_overlay() {
    let (mut app, _) = hovered_sphere();
    let hovered = feedback(&mut app);
    let before = builds(&app);
    let definition = app.document.current().definitions().next().unwrap().id();
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::RenameDefinition {
                id: definition,
                name: "Scan".to_owned(),
            },
        ]))
        .unwrap();
    assert_eq!(feedback(&mut app), hovered);
    assert_eq!(builds(&app), before, "the renamed mesh keeps its overlay");
}

#[test]
fn a_large_mesh_s_overlay_is_painted_once_another_thread_worked_it_out() {
    let (mut app, _) = hovered_sphere();
    let hovered = feedback(&mut app);
    assert!(!hovered.is_empty());
    app.render.mesh_overlays.borrow_mut().clear();
    app.render.mesh_overlays.borrow_mut().build_all_elsewhere();
    let before = builds(&app);

    assert!(
        feedback(&mut app).is_empty(),
        "nothing of it while it is worked out"
    );
    assert!(app.render.mesh_overlays.borrow().is_building());
    app.render.mesh_overlays.borrow_mut().wait_for_builds();
    assert_eq!(feedback(&mut app), hovered);
    assert_eq!(builds(&app), before, "the frames worked none of it out");
}

/// Review 2026-12-02 R1202ac-STL-1301: a mesh's overlays, kept for earlier cameras
/// and being worked out for new ones, hold at most its byte budget together, and the
/// newest camera's is still painted. Counted by number, a wheel zoom over a
/// 10M-triangle scan kept four overlays of some 0.6 GB and worked four more out.
#[test]
fn a_mesh_s_overlays_kept_and_worked_out_stay_within_its_byte_budget() {
    let (mut app, _) = hovered_sphere();
    assert!(!feedback(&mut app).is_empty());
    let one = app.render.mesh_overlays.borrow().resident_bytes();
    assert!(one > 0);
    let budget = one * 5 / 2;
    {
        let mut overlays = app.render.mesh_overlays.borrow_mut();
        overlays.set_occurrence_bytes(budget);
        overlays.build_all_elsewhere();
        overlays.hold_builds();
    }
    for turn in 0..4 {
        app.camera.yaw += 0.3;
        feedback(&mut app);
        let held = app.render.mesh_overlays.borrow().resident_bytes();
        assert!(
            held <= budget,
            "turn {turn}: {held} of {budget} bytes while worked out"
        );
    }
    app.render.mesh_overlays.borrow_mut().let_builds_finish();
    app.render.mesh_overlays.borrow_mut().wait_for_builds();
    for turn in 0..4 {
        app.camera.yaw += 0.3;
        assert!(feedback(&mut app).is_empty(), "worked out elsewhere");
        app.render.mesh_overlays.borrow_mut().wait_for_builds();
        let held = app.render.mesh_overlays.borrow().resident_bytes();
        assert!(held <= budget, "turn {turn}: {held} of {budget} bytes kept");
        assert!(
            !feedback(&mut app).is_empty(),
            "turn {turn}: the newest camera's is painted"
        );
    }
}

/// The bytes an overlay is reckoned to hold before it is worked out are no fewer than
/// it holds: the budget above charges a mesh's first overlay so.
#[test]
fn a_mesh_overlay_holds_no_more_than_it_was_reckoned_to() {
    let (mut app, _) = hovered_sphere();
    assert!(!feedback(&mut app).is_empty());
    let held = app.render.mesh_overlays.borrow().resident_bytes();
    let snapshot = app.document.current();
    let definition = snapshot.definitions().next().unwrap().id();
    let mesh = crate::definition_mesh_body(&snapshot, definition).unwrap();
    let reckoned = <crate::app::mesh_overlay::MeshOverlay as OverlayBytes>::reckoned_bytes(
        mesh.triangles.len(),
        mesh.vertices_mm.len(),
    );
    assert!(held <= reckoned, "{held} held, {reckoned} reckoned");
}

/// R1202ac-MESH-1300: Rotate's copy of a mesh body is previewed as one more GPU
/// instance of its geometry, not projected on the CPU in the frame. Projected, the
/// copy of a 10M-triangle scan took seconds of every pointer move.
#[test]
fn rotate_s_copy_of_a_mesh_is_one_more_gpu_instance_not_projected_in_the_frame() {
    let mut app = app_with_imported_sphere();
    app.enable_headless_instanced_scene();
    let snapshot = app.document.current();
    let path = InstancePath::root(snapshot.occurrences().next().unwrap().id());
    app.select_from_outliner(path.clone(), false);
    // The selected mesh's own overlay, kept for the frames below.
    app.project_viewport_scene(VIEWPORT, false);
    let occurrence_paths = app.selected_instance_paths();
    let drag = RotateDrag {
        source_document_id: snapshot.document_id(),
        source_revision: snapshot.revision_id(),
        selection: app.selected_move_reference().unwrap(),
        centre_mm: app
            .rotation_centre_for(&|candidate| occurrence_paths.contains(candidate))
            .unwrap(),
        occurrence_paths,
        group_id: None,
        axis: Axis::Z,
        reference_mm: None,
        angle_degrees: 90.0,
        copy: true,
    };
    app.set_rotate_session(ToolSessionPhase::Anchor, drag);
    let copy = app.rotation_preview_transforms(true)[&path];
    let before = builds(&app);

    let scene = app.project_viewport_scene(VIEWPORT, false);
    assert_eq!(builds(&app), before, "no frame projects the copy");
    let plan = scene.scene_plan.expect("the GPU scene draws the mesh");
    let instances = &plan.batches()[0].instances;
    assert_eq!(instances.len(), 2, "the mesh and its copy");
    assert_eq!(
        instances[1].transform,
        copy.matrix().map(|value| value as f32)
    );
    assert_eq!(instances[1].color, instances[0].color);
}

/// A large mesh's render geometry is built on another thread: the viewport's
/// plan leaves it out until then and afterwards draws the geometry built at
/// once, which an edit elsewhere keeps. Built in the frame, a 2.6M-triangle
/// STL froze the window for 2 s after its import and again after its exact
/// evaluation came back.
#[test]
fn a_large_mesh_is_drawn_once_another_thread_built_it() {
    let mut app = app_with_imported_stl(jagged_sphere_binary_stl(100, 120));
    let snapshot = app.document.current();
    let fingerprints = |plan: &renderer::InstancedRenderPlan| {
        plan.batches()
            .iter()
            .map(|batch| batch.geometry.fingerprint().to_owned())
            .collect::<Vec<_>>()
    };
    let at_once = renderer::InstancedRenderPlan::from_snapshot(
        &snapshot,
        &app.exact.results,
        &mut renderer::DerivedRenderCache::default(),
    );
    assert!(at_once.batches()[0].geometry.index_count() / 3 >= 20_000);

    app.render.cache = renderer::DerivedRenderCache::for_viewport();
    let first = app.rebuild_render_plan(&snapshot);
    assert_eq!(first.geometry_count(), 0, "left out while it is built");
    assert!(app.render.cache.building_meshes());
    app.render
        .cache
        .wait_for_meshes(app.file.container_data.blobs());
    let built = app.rebuild_render_plan(&snapshot);
    assert_eq!(fingerprints(&built), fingerprints(&at_once));
    let builds = app.render.cache.stats().geometry_builds;

    let occurrence = snapshot.occurrences().next().unwrap().id();
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceTransform {
                id: occurrence,
                transform: Transform::from_translation(10.0, -5.0, 3.0).unwrap(),
            },
        ]))
        .unwrap();
    let after = app.document.current();
    let moved = app.rebuild_render_plan(&after);
    assert!(
        !app.render.cache.building_meshes(),
        "a moved mesh is not built again"
    );
    assert_eq!(app.render.cache.stats().geometry_builds, builds);
    assert!(Arc::ptr_eq(
        &built.batches()[0].geometry,
        &moved.batches()[0].geometry
    ));
}

/// The window's renderer writes a large geometry to the GPU a frame's budget at a
/// time and draws it only once all of it is there. Written in one frame, the
/// 440 MB of a 2.6M-triangle STL froze the window when it first appeared.
#[test]
fn a_large_geometry_is_written_to_the_gpu_over_frames_and_drawn_whole() {
    let app = app_with_imported_stl(jagged_sphere_binary_stl(100, 120));
    let plan = renderer::InstancedRenderPlan::from_snapshot(
        &app.document.current(),
        &app.exact.results,
        &mut renderer::DerivedRenderCache::default(),
    );
    const BUDGET: u64 = 1 << 20;
    let (device, queue) = ketchup_test_gpu::gpu_device();
    device.push_error_scope(wgpu::ErrorFilter::Validation);
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut renderer = renderer::GpuInstancedRenderer::new(&device, &queue, format)
        .with_frame_upload_budget(BUDGET, eframe::egui::Context::default());
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("upload test target"),
        size: wgpu::Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let frame = |renderer: &mut renderer::GpuInstancedRenderer| {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.prepare(
            &device,
            &queue,
            &mut encoder,
            &plan,
            renderer::GpuFrameDescriptor {
                world_to_clip: [
                    0.01, 0.0, 0.0, 0.0, 0.0, 0.01, 0.0, 0.0, 0.0, 0.0, 0.01, 0.0, 0.0, 0.0, 0.5,
                    1.0,
                ],
                view_depth: [0.0, 0.0, 1.0, 0.0],
                section: [0.0; 4],
                framebuffer_size: [16, 16],
                viewport: [0, 0, 16, 16],
            },
        );
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("upload test pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            renderer.paint(&mut pass);
        }
        queue.submit([encoder.finish()]);
        renderer.stats()
    };

    let geometry = &plan.batches()[0].geometry;
    let bytes = geometry.vertex_bytes_on_gpu();
    assert!(bytes > 2 * BUDGET, "{bytes} bytes");
    let first = frame(&mut renderer);
    assert_eq!(first.geometries_uploading, 1);
    assert_eq!(
        first.draw_calls, 0,
        "nothing of it is drawn while it is written"
    );
    let mut frames = 1_u64;
    while renderer.stats().geometries_uploading > 0 {
        let stats = frame(&mut renderer);
        frames += 1;
        assert!(frames <= 1000, "the upload finishes");
        if stats.geometries_uploading > 0 {
            assert_eq!(stats.draw_calls, 0);
        }
    }
    // A frame leaves unused less than a vertex of its budget.
    let fewest = bytes.div_ceil(BUDGET);
    assert!((fewest..=fewest + 1).contains(&frames), "{frames} frames");
    // Stats add up over frames: drawn in the frame its last bytes are written,
    // then once in each later frame.
    assert_eq!(renderer.stats().draw_calls, 1, "drawn whole once written");
    let drawn = frame(&mut renderer);
    assert_eq!(drawn.draw_calls, 2, "drawn again the next frame");
    assert_eq!(
        drawn.geometry_uploads, 1,
        "written once, not again per frame"
    );
    device.poll(wgpu::PollType::Wait).expect("GPU finishes");
    assert!(pollster::block_on(device.pop_error_scope()).is_none());
}

/// Once a geometry is wholly on the GPU the window keeps no copy of its vertices: kept,
/// a 10M-triangle STL held 1.7 GB in memory besides the GPU's (review 2026-12-02
/// R1202ac-STL-1301). Another renderer on the device, as the AI's picture of the
/// window makes, draws it from the same buffers.
#[test]
fn a_geometry_on_the_gpu_keeps_no_copy_of_its_vertices() {
    let app = app_with_imported_stl(jagged_sphere_binary_stl(100, 120));
    let mut cache = renderer::DerivedRenderCache::default();
    let plan = renderer::InstancedRenderPlan::from_snapshot(
        &app.document.current(),
        &app.exact.results,
        &mut cache,
    );
    let geometry = Arc::clone(&plan.batches()[0].geometry);
    let triangles = geometry.index_count() / 3;
    assert!(triangles >= 20_000);
    assert!(
        geometry.cpu_bytes() >= 168 * u64::try_from(triangles).unwrap(),
        "built in memory"
    );
    let (device, queue) = ketchup_test_gpu::gpu_device();
    device.push_error_scope(wgpu::ErrorFilter::Validation);
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("release test target"),
        size: wgpu::Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let frame = |renderer: &mut renderer::GpuInstancedRenderer| {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.prepare(
            &device,
            &queue,
            &mut encoder,
            &plan,
            renderer::GpuFrameDescriptor {
                world_to_clip: [
                    0.01, 0.0, 0.0, 0.0, 0.0, 0.01, 0.0, 0.0, 0.0, 0.0, 0.01, 0.0, 0.0, 0.0, 0.5,
                    1.0,
                ],
                view_depth: [0.0, 0.0, 1.0, 0.0],
                section: [0.0; 4],
                framebuffer_size: [16, 16],
                viewport: [0, 0, 16, 16],
            },
        );
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("release test pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            renderer.paint(&mut pass);
        }
        queue.submit([encoder.finish()]);
        renderer.stats()
    };

    let mut window = renderer::GpuInstancedRenderer::new(&device, &queue, format)
        .with_frame_upload_budget(1 << 20, eframe::egui::Context::default());
    let mut frames = 0;
    while frames == 0 || window.stats().geometries_uploading > 0 {
        frame(&mut window);
        frames += 1;
        assert!(frames <= 1000, "the upload finishes");
    }
    assert_eq!(window.stats().draw_calls, 1);
    assert_eq!(
        geometry.cpu_bytes(),
        0,
        "no vertices kept in memory once on the GPU"
    );
    assert_eq!(geometry.index_count() / 3, triangles, "still counted");

    let mut picture = renderer::GpuInstancedRenderer::new(&device, &queue, format);
    let drawn = frame(&mut picture);
    assert_eq!(drawn.geometry_uploads, 0, "drawn from the window's buffers");
    assert_eq!(drawn.draw_calls, 1);
    let again = frame(&mut window);
    assert_eq!(again.draw_calls, 2, "the window still draws it");
    device.poll(wgpu::PollType::Wait).expect("GPU finishes");
    assert!(pollster::block_on(device.pop_error_scope()).is_none());
}
