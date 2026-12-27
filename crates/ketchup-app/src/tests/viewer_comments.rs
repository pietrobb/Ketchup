//! Customer comments returned from the Viewer, opened by the author.

use super::*;
use ketchup_manufacturing::viewer_export::DesktopCameraContext;
use ketchup_model::document::SavedCamera;
use ketchup_view_format as view;

const VIEWPORT: Vec2 = Vec2::new(800.0, 600.0);

fn customer_camera() -> SavedCamera {
    SavedCamera {
        parallel: true,
        yaw_rad: 0.9,
        pitch_rad: 1.1,
        target_z_mm: 30.0,
        zoom: 1.5,
        pan: [40.0, -20.0],
        viewport: None,
    }
}

/// An app with one exported scene and the package written for it.
fn exported() -> (KetchupApp, view::Package) {
    let mut app = KetchupApp::new();
    let rect = Rect::from_min_size(Pos2::ZERO, VIEWPORT);
    app.camera.viewport_rect = Some(rect);
    let scene = app.save_view("Scene").unwrap();
    install_initial_graph_result(&mut app);
    let package = app
        .current_model_viewer_export(&[scene], rect)
        .unwrap()
        .package;
    (app, package)
}

fn comments_on(package: &view::Package) -> view::Comments {
    let short = f64::from(VIEWPORT.x.min(VIEWPORT.y));
    let saved = customer_camera();
    let context = DesktopCameraContext {
        viewport_points: [f64::from(VIEWPORT.x), f64::from(VIEWPORT.y)],
        orbit_target_xy_mm: [BOX_WIDTH_MM * 0.5, BOX_DEPTH_MM * 0.5],
        points_per_mm: saved.zoom * short / 420.0,
        eye_distance_mm: 2_000.0,
    };
    let part = package.manifest.occurrences[0].path.clone();
    let mut comments = view::Comments::new(package).unwrap();
    comments.comments.push(view::Comment {
        id: 1,
        author: Some("Customer A".into()),
        text: "Please round this corner".into(),
        view: view::CommentView {
            camera: context.camera(&saved).unwrap(),
            hidden: vec![],
            style: view::DisplayStyle::Wireframe,
            section: None,
            scene: None,
            shown: None,
        },
        selected: Some(part.clone()),
        arrows: vec![view::Arrow {
            tip: view::Anchor {
                occurrence: Some(part),
                point_mm: [0.0, 0.0, 0.0],
            },
            tail: view::Anchor {
                occurrence: None,
                point_mm: [-300.0, -300.0, 400.0],
            },
        }],
    });
    comments
}

fn package_part(package: &view::Package) -> InstancePath {
    InstancePath::root(OccurrenceId(
        package.manifest.occurrences[0].path.root_occurrence_id,
    ))
}

fn write_comments(path: &Path, comments: &view::Comments, package: &view::Package) {
    comments
        .write(std::fs::File::create(path).unwrap(), package)
        .unwrap();
}

fn screen_points(app: &KetchupApp, rect: Rect) -> Vec<Pos2> {
    [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(BOX_WIDTH_MM, 40.0, 90.0),
        Vec3::new(-150.0, 320.0, 15.0),
    ]
    .into_iter()
    .map(|point| app.project(point, rect))
    .collect()
}

#[test]
fn author_opens_customer_comment_with_its_camera_part_and_arrow_without_editing() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, package) = exported();
    let comments = comments_on(&package);
    let path = directory.path().join("returned.ketchup-comments");
    write_comments(&path, &comments, &package);
    let before = (app.document_revision(), app.undo_step_count());

    let counts = app.import_viewer_comments_from(&path).unwrap();
    assert_eq!(counts.added, 1);
    let mut harness = Harness::builder()
        .with_size(Vec2::new(1600.0, 1000.0))
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.run();
    let title = harness
        .state()
        .catalog
        .text("viewer-received-comments-title");
    harness.get_by_label(&title);
    harness.get_by_label("Please round this corner");
    harness.get_by_label("Customer A").click();
    harness.run();

    let app = harness.state();
    assert_eq!(app.viewer_prep.received.active, Some(0));
    // Where the customer saw the model, framed by the short side of this
    // viewport as the Viewer frames it on any screen.
    let rect = app.camera.viewport_rect.unwrap();
    let ratio = rect.width().min(rect.height()) / VIEWPORT.x.min(VIEWPORT.y);
    let saved = customer_camera();
    let (mut reference, _) = exported();
    reference.camera.projection_mode = ProjectionMode::Parallel;
    reference.camera.yaw = saved.yaw_rad as f32;
    reference.camera.pitch = saved.pitch_rad as f32;
    reference.camera.target_z = saved.target_z_mm;
    reference.camera.zoom = saved.zoom as f32;
    reference.camera.pan = Vec2::new(saved.pan[0] as f32, saved.pan[1] as f32) * ratio;
    let expected = screen_points(&reference, rect);
    let actual = screen_points(app, rect);
    for (actual, expected) in actual.iter().zip(&expected) {
        assert!(
            actual.distance(*expected) < 0.05,
            "{actual:?} != {expected:?}"
        );
    }
    // The arrow ends at the part's local origin, labelled with the comment.
    let snapshot = app.document.current();
    let part_origin = snapshot
        .resolve_instance_path(&package_part(&package))
        .unwrap()
        .world_transform
        .transform_point([0.0; 3]);
    drop(snapshot);
    let overlay = app.received_comment_overlay(rect).unwrap();
    assert_eq!(overlay.arrows.len(), 1);
    assert!(overlay.arrows[0][1].distance(app.project(Vec3::from(part_origin), rect)) < 1e-3);
    let (at, text) = overlay.label.unwrap();
    assert!(rect.contains(at) && overlay.arrows[0].contains(&at));
    assert_eq!(text, "Customer A: Please round this corner");
    assert!(app.view.contains(ViewFlag::Wireframe));
    assert!(
        app.selected_instance_paths()
            .contains(&package_part(&package))
    );
    assert_eq!(before, (app.document_revision(), app.undo_step_count()));
}

#[test]
fn reimport_never_duplicates_and_other_projects_are_refused() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, package) = exported();
    let mut comments = comments_on(&package);
    let file = directory.path().join("returned.ketchup-comments");
    write_comments(&file, &comments, &package);
    let commented = directory.path().join("commented.ketchup-view");
    package
        .write_with_comments(std::fs::File::create(&commented).unwrap(), &comments)
        .unwrap();
    let plain = directory.path().join("plain.ketchup-view");
    package
        .write(std::fs::File::create(&plain).unwrap())
        .unwrap();
    let before = (app.document_revision(), app.undo_step_count());

    assert_eq!(app.import_viewer_comments_from(&file).unwrap().added, 1);
    let again = app.import_viewer_comments_from(&commented).unwrap();
    assert_eq!((again.added, again.updated, again.unchanged), (0, 0, 1));
    assert!(app.import_viewer_comments_from(&plain).is_err());

    // The customer edited the comment and sent it again: replaced, not added.
    comments.comments[0].text = "Round both corners".into();
    write_comments(&file, &comments, &package);
    let edited = app.import_viewer_comments_from(&file).unwrap();
    assert_eq!((edited.added, edited.updated), (0, 1));
    assert_eq!(app.received_viewer_comments().len(), 1);
    assert_eq!(
        app.received_viewer_comments()[0].comment.text,
        "Round both corners"
    );

    let mut foreign = comments.clone();
    foreign.export.source.document_id ^= 1;
    let foreign_file = directory.path().join("foreign.ketchup-comments");
    std::fs::write(&foreign_file, serde_json::to_vec(&foreign).unwrap()).unwrap();
    let error = app.import_viewer_comments_from(&foreign_file).unwrap_err();
    assert_eq!(error.code(), "viewer.comments.project");
    assert!(app.digest.contains(error.reason_text()));
    assert_eq!(app.received_viewer_comments().len(), 1);
    assert_eq!(before, (app.document_revision(), app.undo_step_count()));
}

#[test]
fn damaged_returned_files_are_refused_and_change_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, package) = exported();
    let comments = comments_on(&package);
    let good = directory.path().join("returned.ketchup-comments");
    write_comments(&good, &comments, &package);
    assert_eq!(app.import_viewer_comments_from(&good).unwrap().added, 1);
    let before = (
        app.document_revision(),
        app.undo_step_count(),
        app.received_viewer_comments().to_vec(),
    );

    let comments_bytes = std::fs::read(&good).unwrap();
    let mut commented = Vec::new();
    package
        .write_with_comments(&mut commented, &comments)
        .unwrap();
    let mut flipped = commented.clone();
    let middle = flipped.len() / 2;
    flipped[middle] ^= 0xff;
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    let damaged = [
        ("empty.ketchup-comments", Vec::new()),
        (
            "truncated.ketchup-comments",
            comments_bytes[..comments_bytes.len() / 2].to_vec(),
        ),
        ("garbage.ketchup-comments", vec![0xa5; 4096]),
        ("picture.ketchup-comments", png.clone()),
        (
            "truncated.ketchup-view",
            commented[..commented.len() / 2].to_vec(),
        ),
        ("flipped.ketchup-view", flipped),
        ("picture.ketchup-view", png),
    ];
    for (name, bytes) in damaged {
        let path = directory.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        app.digest.clear();
        let error = app
            .import_viewer_comments_from(&path)
            .expect_err(&format!("{name} was read"));
        assert!(
            !error.reason_text().is_empty() && app.digest.contains(error.reason_text()),
            "{name}: {:?} not shown in {:?}",
            error.reason_text(),
            app.digest
        );
        assert_eq!(
            before,
            (
                app.document_revision(),
                app.undo_step_count(),
                app.received_viewer_comments().to_vec(),
            ),
            "{name} changed the model or the received comments"
        );
    }
}

/// Review 2026-10-31 P3: opening the contexts to a part left every context the
/// author was in before it knew whether the part can be reached, so a comment
/// on a part it could not reach threw the author out of their component.
#[test]
fn a_part_out_of_reach_leaves_the_author_in_their_context() {
    let (mut app, package) = exported();
    assert!(app.enter_occurrence_context(package_part(&package)));
    assert_eq!(app.edit_context_depth(), 1);
    let unreachable = InstancePath::root(OccurrenceId(u64::from(u32::MAX)));
    assert!(!app.select_exact_part(unreachable));
    assert_eq!(app.edit_context_depth(), 1);
}

/// Review 2026-11-01 VW-100: a comment on a part out of reach left the
/// author's contexts while looking for it, and leaving a context invalidates
/// an open import review, so the review was lost though nothing changed.
#[test]
fn a_part_out_of_reach_keeps_an_open_import_review() {
    let (mut app, package) = exported();
    assert!(app.enter_occurrence_context(package_part(&package)));
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plan.dxf");
    let source = b"0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
        0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n100\n21\n0\n\
        0\nENDSEC\n0\nEOF\n"
        .to_vec();
    app.open_drawing_import(path, source);
    let open = |app: &KetchupApp| {
        app.modal
            .get::<PendingDxfImport>()
            .map(|pending| pending.invalidated)
    };
    assert_eq!(open(&app), Some(false), "{}", app.action_digest());
    let unreachable = InstancePath::root(OccurrenceId(u64::from(u32::MAX)));
    assert!(!app.select_exact_part(unreachable));
    assert_eq!(open(&app), Some(false), "the review is still current");
}

/// Every released Viewer and Kečup refuses a field it does not know, so a
/// package or comments file written now must keep the cameras of 0.6.4: each
/// `camera` in them reads with the 0.6.4 definition, copied here as released.
#[test]
fn exported_scenes_and_comments_keep_the_cameras_of_0_6_4() {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    #[expect(dead_code, reason = "only whether it reads matters")]
    struct Camera {
        eye_mm: [f64; 3],
        target_mm: [f64; 3],
        up: [f64; 3],
        projection: Projection,
    }
    #[derive(serde::Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
    #[expect(dead_code, reason = "only whether it reads matters")]
    enum Projection {
        Orthographic {
            short_span_mm: f64,
        },
        Perspective {
            short_fov_radians: f64,
            lens_shift_short: [f64; 2],
        },
    }
    fn cameras(value: &serde_json::Value, found: &mut Vec<serde_json::Value>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, value) in map {
                    if key == "camera" {
                        found.push(value.clone());
                    } else {
                        cameras(value, found);
                    }
                }
            }
            serde_json::Value::Array(items) => items.iter().for_each(|v| cameras(v, found)),
            _ => {}
        }
    }
    let mut app = KetchupApp::new();
    let rect = Rect::from_min_size(Pos2::ZERO, VIEWPORT);
    app.camera.viewport_rect = Some(rect);
    app.camera.projection_mode = ProjectionMode::Parallel;
    let parallel = app.save_view("Parallel").unwrap();
    app.camera.projection_mode = ProjectionMode::Perspective;
    app.camera.pan = Vec2::new(40.0, -20.0);
    let perspective = app.save_view("Perspective").unwrap();
    install_initial_graph_result(&mut app);
    let package = app
        .current_model_viewer_export(&[parallel, perspective], rect)
        .unwrap()
        .package;
    let mut found = Vec::new();
    cameras(
        &serde_json::to_value(&package.manifest).unwrap(),
        &mut found,
    );
    assert_eq!(found.len(), 2, "both scenes");
    cameras(
        &serde_json::to_value(comments_on(&package)).unwrap(),
        &mut found,
    );
    assert_eq!(found.len(), 3, "and the comment");
    for camera in found {
        if let Err(error) = serde_json::from_value::<Camera>(camera.clone()) {
            panic!("Kečup and Viewer 0.6.4 refuse {camera}: {error}");
        }
    }
}

#[test]
fn deleted_commented_part_is_marked_and_never_selected() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, package) = exported();
    let path = directory.path().join("returned.ketchup-comments");
    write_comments(&path, &comments_on(&package), &package);
    app.import_viewer_comments_from(&path).unwrap();
    let snapshot = app.document.current();
    let status = app.received_comment_status(&snapshot, &app.received_viewer_comments()[0]);
    assert_eq!((status.changed, status.missing), (false, 0));
    drop(snapshot);

    let part = OccurrenceId(package.manifest.occurrences[0].path.root_occurrence_id);
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::DeleteOccurrence { id: part },
        ]))
        .unwrap();
    let snapshot = app.document.current();
    let status = app.received_comment_status(&snapshot, &app.received_viewer_comments()[0]);
    assert_eq!((status.changed, status.missing), (true, 1));
    drop(snapshot);
    let revision = app.document_revision();
    assert!(app.show_received_viewer_comment(0));
    assert!(app.selected_instance_paths().is_empty());
    let rect = app.camera.viewport_rect.unwrap();
    let overlay = app.received_comment_overlay(rect).unwrap();
    assert!(overlay.arrows.is_empty(), "no arrow to a deleted part");
    assert_eq!(app.document_revision(), revision);
}

#[test]
fn moved_part_is_flagged_changed_and_arrow_follows_the_same_occurrence() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, package) = exported();
    let path = directory.path().join("returned.ketchup-comments");
    write_comments(&path, &comments_on(&package), &package);
    app.import_viewer_comments_from(&path).unwrap();

    let part = package_part(&package);
    let moved = Transform::from_translation(250.0, 0.0, 0.0).unwrap();
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceTransform {
                id: part.root_occurrence(),
                transform: moved,
            },
        ]))
        .unwrap();
    let snapshot = app.document.current();
    let status = app.received_comment_status(&snapshot, &app.received_viewer_comments()[0]);
    assert_eq!((status.changed, status.missing), (true, 0));
    drop(snapshot);

    let revision = app.document_revision();
    assert!(app.show_received_viewer_comment(0));
    let selected = app.selected_instance_paths();
    assert_eq!(selected.len(), 1);
    assert!(selected.contains(&part), "same occurrence, not a lookalike");
    let rect = app.camera.viewport_rect.unwrap();
    let overlay = app.received_comment_overlay(rect).unwrap();
    let tip = app.project(Vec3::new(250.0, 0.0, 0.0), rect);
    assert_eq!(overlay.arrows.len(), 1);
    assert!(
        (overlay.arrows[0][1] - tip).length() < 0.5,
        "arrow points at the part where it is now"
    );
    assert_eq!(app.document_revision(), revision, "comments never edit");
}
