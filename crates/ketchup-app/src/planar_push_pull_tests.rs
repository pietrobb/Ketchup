use super::*;
use crate::exact_candidate::{CONFIRMATION_WAIT, ExactCandidate};
use ketchup_application::evaluation::publish_exact_products;

pub(crate) const TEST_PRISM_DEFINITION: DefinitionId = DefinitionId(17);

pub(crate) fn prism(points: &[[f64; 2]], transform: Transform) -> KetchupApp {
    let mut app = KetchupApp::new();
    app.new_document();
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: TEST_PRISM_DEFINITION,
                name: "Polygon".into(),
            },
            CanonicalCommand::CreateFeature {
                id: FeatureId(1),
                definition_id: TEST_PRISM_DEFINITION,
                name: "Line loop".into(),
                kind: FeatureKind::Profile {
                    closed: true,
                    segments: (0..points.len())
                        .map(|i| ProfileSegment::Line {
                            start_mm: points[i],
                            end_mm: points[(i + 1) % points.len()],
                        })
                        .collect(),
                },
            },
            CanonicalCommand::CreateFeature {
                id: FeatureId(2),
                definition_id: TEST_PRISM_DEFINITION,
                name: "Extrusion".into(),
                kind: FeatureKind::extrusion(FeatureId(1), Dimension::new("12", 12.0).unwrap()),
            },
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(1),
                definition_id: TEST_PRISM_DEFINITION,
                name: "Prism".into(),
                transform,
                parent: None,
                tags: Default::default(),
                visible: true,
            },
        ]))
        .unwrap();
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
    let products = task.wait(Duration::from_secs(30)).unwrap();
    let report = publish_exact_products(
        &mut app.document,
        &mut app.exact.results,
        &mut app.exact.topology_results,
        &task,
        products,
    )
    .unwrap();
    assert!(report.complete && report.topology_complete, "{report:?}");
    app.exact.source = Some(ketchup_application::evaluation::exact_source(&snapshot));
    app
}

fn package(app: &KetchupApp) -> Arc<ExactBodyPackage> {
    app.exact
        .topology_results
        .get_render(&app.document.current(), TEST_PRISM_DEFINITION)
        .unwrap()
        .clone()
}

fn volume(app: &KetchupApp) -> f64 {
    let package = package(app);
    let ExactBodyPackage::Graph(graph) = package.as_ref() else {
        panic!("Graph required")
    };
    assert_eq!(graph.topology_counts[3..], [1, 1]);
    assert!(graph.volume_mm3 > 0.0);
    graph.volume_mm3
}

pub(crate) fn wait_preview(app: &mut KetchupApp) {
    if app.push_pull.face_offset_evaluation.is_none() {
        app.begin_face_offset_evaluation();
    }
    poll_until(app, |app| {
        app.push_pull
            .face_offset_evaluation
            .as_ref()
            .is_none_or(|evaluation| evaluation.task.is_none())
    });
    assert!(
        app.push_pull
            .face_offset_evaluation
            .as_ref()
            .is_some_and(|evaluation| evaluation.ready),
        "{}",
        app.digest
    );
}

fn select(app: &mut KetchupApp, ordinal: u32) {
    let producer_feature_id = package(app).producer_feature_id();
    assert!(app.select_topological_locator(TopologicalPickLocator {
        instance_path: InstancePath::root(OccurrenceId(1)),
        producer_feature_id,
        kind: TopologicalElementKind::Face,
        ordinal
    }));
    assert_eq!(
        app.selection.primary.as_ref().unwrap().element,
        ElementId::TopologicalFace(ordinal)
    );
}

#[test]
fn program_push_pull_updates_source_and_survives_save_open_with_identity() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("program-push-pull.ketchup");
    let source = ketchup_model::document::RuleProgramSource { variants: Default::default(),
        file_name: "program-push-pull.star".to_owned(),
        source: "H = param(\"height\", 18)\npart = extrude(\"board\", profile=[[\"front\", [0, 0], [100, 0]], [\"right\", [100, 0], [100, 50]], [\"back\", [100, 50], [0, 50]], [\"left\", [0, 50], [0, 0]]], distance=H)".to_owned(),
        overrides: BTreeMap::new(),
    };
    let mut session =
        ketchup_application::DocumentSession::new(ketchup_application::SessionSettings::default());
    let initial = session.apply_rule_program(source, false).unwrap().snapshot;
    let occurrence_id = initial.occurrences().next().unwrap().id();
    session
        .save(&path, ketchup_application::SaveOptions { overwrite: false })
        .unwrap();

    let mut app = KetchupApp::new().with_dialogs(Box::new(
        crate::dialogs::ScriptedFileDialogs::new().always_confirm_high_risk_as(1),
    ));
    assert!(app.open_document_path(&path));
    let worker = exact_worker_candidates()
        .into_iter()
        .find(|candidate| candidate.is_file())
        .expect("build ketchup-exact-worker alongside the app tests");
    app.headless_force_exact_worker_path(&worker);
    let snapshot = app.document.current();
    let definition_id = snapshot.occurrence(occurrence_id).unwrap().definition_id();
    let definition = snapshot.definition(definition_id).unwrap();
    let graph = ketchup_model::exact_brep_graph::ExactBRepGraph::from_snapshot(
        &snapshot,
        definition_id,
        *definition.feature_ids().last().unwrap(),
    )
    .unwrap();
    assert_eq!(graph.profiles[0].segment_entity_ids, [1, 2, 3, 4]);
    let task = ketchup_application::evaluation::start_exact_evaluation(
        snapshot.clone(),
        &app.file.container_data,
        &app.exact.results,
        &app.exact.topology_results,
        Some(worker),
        || {},
    );
    let products = task.wait(Duration::from_secs(30)).unwrap();
    let report = publish_exact_products(
        &mut app.document,
        &mut app.exact.results,
        &mut app.exact.topology_results,
        &task,
        products,
    )
    .unwrap();
    assert!(report.complete && report.topology_complete, "{report:?}");
    app.exact.source = Some(ketchup_application::evaluation::exact_source(&snapshot));

    let package = app
        .exact
        .topology_results
        .get_render(&snapshot, definition_id)
        .unwrap();
    let producer_feature_id = package.producer_feature_id();
    let end_ordinal = package
        .topological_references()
        .iter()
        .filter(|reference| reference.kind == TopologicalElementKind::Face)
        .position(|reference| reference.producer_element_id == ExactFaceRole::Top.semantic_role())
        .unwrap_or_else(|| panic!("missing end face in {:?}", package.topological_references()))
        as u32;
    assert!(app.select_topological_locator(TopologicalPickLocator {
        instance_path: InstancePath::root(occurrence_id),
        producer_feature_id,
        kind: TopologicalElementKind::Face,
        ordinal: end_ordinal,
    }));
    let revision = app.document_revision();
    let undo_steps = app.undo_step_count();
    let mut harness = egui_kittest::Harness::builder()
        .with_size(Vec2::new(1600.0, 1000.0))
        .with_step_dt(1.0 / 60.0)
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.step();
    harness.state_mut().dispatch_command(AppCommand::PushPull);
    harness.state_mut().set_push_pull_distance_input("7");
    assert!(harness.state_mut().start_preview());
    wait_preview(harness.state_mut());
    assert!(harness.state_mut().confirm_preview());

    assert_eq!(harness.state().document_revision(), revision + 1);
    assert_eq!(harness.state().undo_step_count(), undo_steps + 1);
    assert_eq!(
        harness
            .state()
            .document
            .current()
            .occurrences()
            .next()
            .unwrap()
            .id(),
        occurrence_id
    );
    assert_eq!(
        harness
            .state()
            .document
            .current_rule_program()
            .unwrap()
            .overrides["height"],
        25.0
    );
    assert!(harness.state_mut().undo());
    assert!(
        !harness
            .state()
            .document
            .current_rule_program()
            .unwrap()
            .overrides
            .contains_key("height")
    );
    assert_eq!(
        harness
            .state()
            .document
            .current()
            .occurrences()
            .next()
            .unwrap()
            .id(),
        occurrence_id
    );
    assert!(harness.state_mut().redo());
    assert_eq!(
        harness
            .state()
            .document
            .current_rule_program()
            .unwrap()
            .overrides["height"],
        25.0
    );
    assert!(harness.state_mut().save_document_to(&path));

    let mut reopened = ketchup_application::DocumentSession::open(
        &path,
        ketchup_application::SessionSettings::default(),
    )
    .unwrap();
    let reopened_source = reopened.rule_program().unwrap().clone();
    let reopened_digest = reopened.snapshot().canonical_digest().to_owned();
    assert_eq!(
        reopened.snapshot().occurrences().next().unwrap().id(),
        occurrence_id
    );
    let rerun = reopened.apply_rule_program(reopened_source, false).unwrap();
    assert_eq!(rerun.snapshot.canonical_digest(), reopened_digest);
    assert_eq!(
        rerun.snapshot.occurrences().next().unwrap().id(),
        occurrence_id
    );
}

/// The user trial: open the example table, Push/Pull the top of the drilled
/// table top, undo/redo, save and reopen.
#[test]
fn table_top_push_pull_rewrites_program_through_undo_redo_and_save_open() {
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/programs/table.ketchup");
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("table.ketchup");
    std::fs::copy(&fixture, &path).unwrap();
    let worker = exact_worker_candidates()
        .into_iter()
        .find(|candidate| candidate.is_file())
        .expect("build ketchup-exact-worker alongside the app tests");

    let mut app = KetchupApp::new().with_dialogs(Box::new(
        crate::dialogs::ScriptedFileDialogs::new().always_confirm_high_risk_as(1),
    ));
    assert!(app.open_document_path(&path));
    app.headless_force_exact_worker_path(&worker);
    let snapshot = app.document.current();
    let occurrence_ids = snapshot
        .occurrences()
        .map(|occurrence| occurrence.id())
        .collect::<Vec<_>>();
    assert_eq!(occurrence_ids.len(), 5);
    let top = snapshot
        .occurrences()
        .find(|occurrence| occurrence.name() == "table/top")
        .unwrap()
        .id();
    let definition_id = snapshot.occurrence(top).unwrap().definition_id();
    let task = ketchup_application::evaluation::start_exact_evaluation(
        snapshot.clone(),
        &app.file.container_data,
        &app.exact.results,
        &app.exact.topology_results,
        Some(worker),
        || {},
    );
    let products = task.wait(Duration::from_secs(60)).unwrap();
    let report = publish_exact_products(
        &mut app.document,
        &mut app.exact.results,
        &mut app.exact.topology_results,
        &task,
        products,
    )
    .unwrap();
    assert!(report.complete && report.topology_complete, "{report:?}");
    app.exact.source = Some(ketchup_application::evaluation::exact_source(&snapshot));

    let package = app
        .exact
        .topology_results
        .get_render(&snapshot, definition_id)
        .unwrap();
    let producer_feature_id = package.producer_feature_id();
    let top_face = package
        .topological_references()
        .iter()
        .filter(|reference| reference.kind == TopologicalElementKind::Face)
        .position(|reference| reference.producer_element_id == ExactFaceRole::Top.semantic_role())
        .unwrap_or_else(|| {
            panic!(
                "table top has no top face: {:?}",
                package.topological_references()
            )
        }) as u32;
    assert!(app.select_topological_locator(TopologicalPickLocator {
        instance_path: InstancePath::root(top),
        producer_feature_id,
        kind: TopologicalElementKind::Face,
        ordinal: top_face,
    }));
    let undo_steps = app.undo_step_count();
    let mut harness = egui_kittest::Harness::builder()
        .with_size(Vec2::new(1600.0, 1000.0))
        .with_step_dt(1.0 / 60.0)
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.step();
    harness.state_mut().dispatch_command(AppCommand::PushPull);
    harness.state_mut().set_push_pull_distance_input("7");
    assert!(harness.state_mut().start_preview());
    wait_preview(harness.state_mut());
    assert!(
        harness.state_mut().confirm_preview(),
        "{}",
        harness.state().digest
    );

    // top_thickness sets the depth of the legs' dowel holes too, so the top
    // alone gets a push_pull() line, not the parameter (review 2026-10-19 WB-2).
    let line = "push_pull(\"table/top\", face=\"z+\", distance=7, name=\"GUI Push/Pull 1\")";
    let pushed = |program: &ketchup_model::document::RuleProgramSource| {
        assert!(program.overrides.is_empty(), "{:?}", program.overrides);
        program.source.contains(line)
    };
    let top_pushed = |app: &KetchupApp| pushed(app.document.current_rule_program().unwrap());
    let ids = |app: &KetchupApp| {
        app.document
            .current()
            .occurrences()
            .map(|occurrence| occurrence.id())
            .collect::<Vec<_>>()
    };
    assert_eq!(harness.state().undo_step_count(), undo_steps + 1);
    assert!(
        top_pushed(harness.state()),
        "{:?}",
        harness.state().document.current_rule_program()
    );
    assert_eq!(ids(harness.state()), occurrence_ids);
    assert!(harness.state_mut().undo());
    assert!(!top_pushed(harness.state()));
    assert!(harness.state_mut().redo());
    assert!(top_pushed(harness.state()));
    assert_eq!(ids(harness.state()), occurrence_ids);
    assert!(harness.state_mut().save_document_to(&path));

    let reopened = ketchup_application::DocumentSession::open(
        &path,
        ketchup_application::SessionSettings::default(),
    )
    .unwrap();
    assert!(pushed(reopened.rule_program().unwrap()));
    assert_eq!(
        reopened
            .snapshot()
            .occurrences()
            .map(|occurrence| occurrence.id())
            .collect::<Vec<_>>(),
        occurrence_ids
    );
}

#[test]
fn continuous_motion_paints_surface_preview_without_waiting_for_exact_worker() {
    let mut app = prism(
        &[[0.0, 0.0], [40.0, 0.0], [8.0, 30.0]],
        Transform::identity(),
    );
    select(&mut app, 1);
    let digest = app.canonical_digest();
    let steps = app.undo_step_count();
    let context = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    for distance in [1, 2, 5, -1, -3, 4] {
        app.set_push_pull_distance_input(distance.to_string());
        assert!(app.start_preview());
        let output = context.run(egui::RawInput::default(), |context| {
            let painter = context.layer_painter(egui::LayerId::background());
            app.paint_face_offset_guide(&painter, rect);
        });
        assert!(
            crate::viewport_feedback::output_has_fill(&output.shapes, &[], |fill| fill
                != Color32::TRANSPARENT),
            "every pointer update must paint a filled surface, not only an arrow"
        );
        assert!(app.push_pull.face_offset_evaluation.is_none());
        assert_eq!(app.canonical_digest(), digest);
        assert_eq!(app.undo_step_count(), steps);
    }
    app.cancel_preview();
    let output = context.run(egui::RawInput::default(), |context| {
        app.paint_face_offset_guide(&context.layer_painter(egui::LayerId::background()), rect);
    });
    assert!(output.shapes.is_empty());
}

#[test]
fn continuous_motion_defers_exact_worker_until_idle_or_confirmation() {
    let mut app = prism(
        &[[0.0, 0.0], [40.0, 0.0], [8.0, 30.0]],
        Transform::identity(),
    );
    select(&mut app, 0);
    let undo_steps = app.undo_step_count();

    for step in 1..=120 {
        app.set_push_pull_distance_input((f64::from(step) / 10.0).to_string());
        assert!(app.start_preview());
        assert!(
            app.push_pull.face_offset_evaluation.is_none(),
            "live pointer motion must not spawn overlapping exact workers"
        );
    }

    // The confirmation evaluates the one exact offset it commits, at once.
    let revision = app.document_revision();
    assert!(app.confirm_preview_and_wait(), "{}", app.digest);
    assert!(app.document_revision() > revision);
    assert_eq!(app.undo_step_count(), undo_steps + 1);
}

#[test]
fn every_polygon_face_supports_signed_offset_and_repeated_edit_with_exact_undo() {
    let polygons = [
        vec![[0.0, 0.0], [40.0, 0.0], [8.0, 30.0]],
        vec![
            [0.0, 0.0],
            [40.0, 0.0],
            [35.0, 20.0],
            [20.0, 30.0],
            [0.0, 20.0],
        ],
        vec![
            [0.0, 0.0],
            [40.0, 0.0],
            [40.0, 15.0],
            [15.0, 15.0],
            [15.0, 35.0],
            [0.0, 35.0],
        ],
    ];
    let transform = Transform::from_matrix([
        0.8, -0.6, 0.0, 100.0, 0.6, 0.8, 0.0, -30.0, 0.0, 0.0, 1.0, 5.0, 0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap();
    for points in polygons {
        for ordinal in 0..points.len() as u32 + 2 {
            for distance in [2.0, -2.0] {
                let mut app = prism(&points, transform);
                let original_digest = app.canonical_digest();
                let original_volume = volume(&app);
                let original_steps = app.undo_step_count();
                select(&mut app, ordinal);
                let selected = app.selection.primary.clone().unwrap();
                let face = app.selected_planar_face(&selected).unwrap();
                assert!((length(face.normal) - 1.0).abs() < 1.0e-9);
                let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
                let source_package = package(&app);
                let reference = source_package
                    .topological_reference(TopologicalElementKind::Face, ordinal)
                    .unwrap();
                let triangle = source_package
                    .triangles()
                    .iter()
                    .enumerate()
                    .find(|(index, _)| {
                        source_package.topological_reference_for_triangle(*index) == Some(reference)
                    })
                    .unwrap()
                    .1;
                let center = triangle.vertex_indices.into_iter().fold(
                    Vec3::new(0.0, 0.0, 0.0),
                    |sum, index| {
                        let [x, y, z] = source_package.vertices()[index as usize].position_mm;
                        sum + transform_model_point(transform, Vec3::new(x, y, z))
                    },
                ) * (1.0 / 3.0);
                let pointer = app.project(center, rect);
                let (direction, scale) = app
                    .push_pull_screen_projection(&selected, pointer, rect)
                    .unwrap();
                let expected = app.project(center + face.normal, rect) - app.project(center, rect);
                if expected.length() > 1.0e-4 {
                    assert!(
                        direction.dot(expected.normalized()) > 0.999_999,
                        "face {ordinal}: physical={:?}, resolved={:?}, normal={:?}",
                        direction * scale,
                        expected,
                        face.normal
                    );
                }
                app.set_push_pull_distance_input(distance.to_string());
                assert!(app.start_preview(), "{ordinal}, {distance}: {}", app.digest);
                assert_eq!(app.canonical_digest(), original_digest);
                let drag_mesh = app
                    .face_offset_drag_mesh()
                    .expect("immediate surface preview");
                let source_triangles = source_package
                    .triangles()
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| {
                        source_package.topological_reference_for_triangle(*index) == Some(reference)
                    })
                    .map(|(_, triangle)| triangle)
                    .collect::<Vec<_>>();
                assert_eq!(drag_mesh.caps.len(), source_triangles.len());
                assert_eq!(
                    drag_mesh.walls.len(),
                    if face.normal.z.abs() > 0.99 {
                        points.len()
                    } else {
                        4
                    },
                    "no walls on internal triangulation edges"
                );
                for (cap, triangle) in drag_mesh.caps.iter().zip(&source_triangles) {
                    for (moved, index) in cap.iter().zip(triangle.vertex_indices) {
                        let [x, y, z] = source_package.vertices()[index as usize].position_mm;
                        let before = transform_model_point(transform, Vec3::new(x, y, z));
                        let after = transform_model_point(transform, *moved);
                        assert!(
                            length(after - before - face.normal * distance) < 1.0e-8,
                            "live cap must follow the selected face normal and signed world distance"
                        );
                    }
                }
                wait_preview(&mut app);
                assert!(
                    app.face_offset_drag_mesh().is_none(),
                    "exact preview replaces the live sweep"
                );
                let exact_preview = app
                    .face_offset_preview_package(TEST_PRISM_DEFINITION)
                    .unwrap();
                let ExactBodyPackage::Graph(preview_graph) = exact_preview.as_ref() else {
                    panic!()
                };
                assert_eq!(preview_graph.topology_counts[3..], [1, 1]);
                assert!(app.confirm_preview_and_wait());
                let committed = app
                    .exact
                    .results
                    .get_render(&app.document.current(), TEST_PRISM_DEFINITION)
                    .unwrap()
                    .clone();
                assert_eq!(exact_preview.vertices(), committed.vertices());
                assert_eq!(exact_preview.triangles(), committed.triangles());
                let result_volume = volume(&app);
                assert!(
                    (result_volume - original_volume) * distance > 0.0,
                    "{ordinal}, {distance}: {original_volume} -> {result_volume}"
                );
                assert!((result_volume - preview_graph.volume_mm3).abs() < 1.0e-8);
                assert_eq!(app.undo_step_count(), original_steps + 1);
                let committed = app.canonical_digest();
                assert!(app.undo());
                assert_eq!(app.canonical_digest(), original_digest);
                assert!(app.redo());
                assert_eq!(app.canonical_digest(), committed);
                let next = package(&app)
                    .topological_references()
                    .iter()
                    .filter(|reference| reference.kind == TopologicalElementKind::Face)
                    .enumerate()
                    .find_map(|(index, reference)| {
                        planar_face(&package(&app), reference, transform)
                            .filter(|next| dot(next.normal, face.normal) > 0.999)
                            .map(|_| index as u32)
                    })
                    .unwrap();
                select(&mut app, next);
                app.set_push_pull_distance_input("1");
                assert!(app.start_preview());
                wait_preview(&mut app);
                assert!(app.confirm_preview_and_wait());
                assert!(volume(&app) > result_volume);
                let saved = ketchup_model::persistence::save_document_store(
                    &app.document,
                    &app.file.container_data,
                )
                .unwrap();
                let reopened = ketchup_model::persistence::load(&saved)
                    .unwrap()
                    .into_editable()
                    .ok()
                    .unwrap();
                assert_eq!(
                    reopened.current().canonical_digest(),
                    app.canonical_digest()
                );
            }
        }
    }
}

#[test]
fn physical_pick_keeps_distinct_slanted_faces_and_binds_push_pull() {
    let mut app = prism(
        &[
            [0.0, 0.0],
            [50.0, 0.0],
            [45.0, 10.0],
            [35.0, 20.0],
            [0.0, 20.0],
        ],
        Transform::identity(),
    );
    let package = package(&app);
    let ExactBodyPackage::Graph(graph) = package.as_ref() else {
        panic!()
    };
    let faces = package
        .topological_references()
        .iter()
        .filter(|reference| reference.kind == TopologicalElementKind::Face)
        .enumerate()
        .map(|(ordinal, reference)| {
            let mut face = planar_face(&package, reference, Transform::identity()).unwrap();
            let vertices = graph
                .triangles
                .iter()
                .zip(graph.triangle_face_ordinals.iter())
                .filter(|(_, index)| **index == ordinal as u32)
                .flat_map(|(triangle, _)| triangle.vertex_indices)
                .map(|index| {
                    let p = graph.vertices[index as usize].position_mm;
                    Vec3::new(p[0], p[1], p[2])
                })
                .collect::<Vec<_>>();
            face.origin = vertices
                .iter()
                .copied()
                .fold(Vec3::new(0.0, 0.0, 0.0), |sum, p| sum + p)
                * (1.0 / vertices.len() as f64);
            (ordinal as u32, face)
        })
        .collect::<Vec<_>>();
    let mut by_axis = BTreeMap::<ElementId, Vec<u32>>::new();
    for (ordinal, face) in &faces {
        by_axis
            .entry(face_element_from_normal(face.normal))
            .or_default()
            .push(*ordinal);
    }
    assert!(by_axis.values().any(|faces| faces.len() >= 2));
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    for (ordinal, face) in faces.iter().filter(|(_, face)| face.normal.z.abs() < 0.1) {
        let pointer = app.project(face.origin, rect);
        let result = app.pick_result_at_screen(pointer, rect, 0.0).unwrap();
        let hit = result
            .overlapping
            .iter()
            .find(|hit| hit.reference.element == ElementId::TopologicalFace(*ordinal))
            .expect("physical overlap retains selected face");
        app.select_push_pull_target(hit.reference.clone(), pointer, rect);
        assert_eq!(app.selection.topological.len(), 1);
        assert_eq!(app.selection.primary.as_ref(), Some(&hit.reference));
        assert!(app.selected_planar_face(&hit.reference).is_some());
    }
}

#[test]
fn viewport_direct_drag_commits_slanted_face_without_initial_box() {
    let mut app = prism(
        &[[0.0, 0.0], [40.0, 0.0], [8.0, 30.0]],
        Transform::identity(),
    );
    app.camera.yaw = 0.8;
    app.camera.pitch = 0.9;
    app.dispatch_command(AppCommand::PushPull);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(Vec2::new(1600.0, 1000.0))
        .with_step_dt(1.0 / 60.0)
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.step();
    let point = Vec3::new(24.0, 15.0, 6.0);
    let pointer = harness.state().viewport_position(point).unwrap();
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(pointer));
    harness.step();
    assert!(matches!(
        harness.state().hover.target.as_ref().unwrap().element,
        ElementId::TopologicalFace(_)
    ));
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: pointer,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    let selected = harness.state().selection.primary.clone().unwrap();
    let face = harness.state().selected_planar_face(&selected).unwrap();
    assert!(
        face.normal.x.abs() > 0.1 && face.normal.y.abs() > 0.1,
        "{face:?}"
    );
    let rect = harness.state().viewport_rect().unwrap();
    let ray = harness.state().view_ray(pointer, rect).unwrap();
    let snapshot = harness.state().document.current();
    let topology = harness
        .state()
        .topology_results_for_snapshot(&snapshot)
        .unwrap();
    let hit = ExactInteractionProjection::from_snapshot(&snapshot, topology)
        .exact_surface_picks(ray)
        .into_iter()
        .find(|hit| {
            harness.state().exact_hit_element(hit).as_ref() == Some(&selected.element)
                && hit.instance_path == selected.instance_path
        })
        .unwrap();
    let expected_screen_normal = harness
        .state()
        .project(hit.position_mm + hit.outward_normal, rect)
        - harness.state().project(hit.position_mm, rect);
    let expected_screen_normal = expected_screen_normal.normalized();
    let drag = harness.state().gesture.drag.get::<PushPullDrag>().unwrap();
    assert!(drag.screen_normal.dot(expected_screen_normal) > 0.999_999);
    let before_package = package(harness.state());
    let before_support = before_package
        .vertices()
        .iter()
        .map(|vertex| {
            let [x, y, z] = vertex.position_mm;
            dot(Vec3::new(x, y, z), hit.outward_normal)
        })
        .fold(f64::NEG_INFINITY, f64::max);
    let drag_target = harness
        .state()
        .viewport_position(point + face.normal * 8.0)
        .unwrap();
    let before = harness.state().document_revision();
    let steps = harness.state().undo_step_count();
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(drag_target));
    harness.step();
    assert!(
        harness.state().preview_action_digest().is_some(),
        "snap={:?}, distance={}, source={face:?}",
        harness.state().hover.snap,
        harness.state().push_pull.distance_input
    );
    for distance in [4.0, -2.0, 8.0] {
        let position = harness
            .state()
            .viewport_position(point + face.normal * distance)
            .unwrap();
        harness
            .input_mut()
            .events
            .push(egui::Event::PointerMoved(position));
        harness.step();
        let mesh = harness
            .state()
            .face_offset_drag_mesh()
            .expect("visible mesh while dragging");
        assert!((mesh.distance_mm - distance).abs() < 1.0e-6);
        for vertex in mesh.caps.iter().flatten() {
            assert!((dot(*vertex - face.origin, face.normal) - distance).abs() < 1.0e-6);
        }
        let projected = mesh.caps[0]
            .map(|p| harness.state().project(p, rect))
            .to_vec();
        assert!(
            crate::viewport_feedback::output_has_fill(
                &harness.output().shapes,
                &projected,
                |fill| fill != Color32::TRANSPARENT
            ),
            "viewport output must contain the current displaced face, not just the helper data"
        );
    }
    let state = harness.state();
    let snapshot = state.document.current();
    let projection =
        ExactInteractionProjection::from_snapshot(&snapshot, &state.exact.topology_results);
    assert!(
        state.viewport_boxes(&snapshot, &projection).is_empty(),
        "side-face offset must not draw the original profile extruded along Z"
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    let visible_preview = loop {
        if let Some(preview) = harness
            .state()
            .face_offset_preview_package(TEST_PRISM_DEFINITION)
        {
            break preview;
        }
        assert!(
            Instant::now() < deadline,
            "idle drag did not produce exact preview"
        );
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    };
    assert_eq!(harness.state().document_revision(), before);
    assert_eq!(harness.state().undo_step_count(), steps);
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: drag_target,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    let deadline = Instant::now() + Duration::from_secs(60);
    while harness.state().document_revision() == before {
        assert!(Instant::now() < deadline, "{}", harness.state().digest);
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
    assert_eq!(harness.state().document_revision(), before + 1);
    assert_eq!(harness.state().undo_step_count(), steps + 1);
    assert!(volume(harness.state()) > 7200.0);
    let committed = harness
        .state()
        .exact
        .results
        .get_render(&harness.state().document.current(), TEST_PRISM_DEFINITION)
        .unwrap()
        .clone();
    assert_eq!(
        visible_preview.result_fingerprint(),
        committed.result_fingerprint()
    );
    assert_eq!(visible_preview.vertices(), committed.vertices());
    assert_eq!(visible_preview.triangles(), committed.triangles());
    let after_support = package(harness.state())
        .vertices()
        .iter()
        .map(|vertex| {
            let [x, y, z] = vertex.position_mm;
            dot(Vec3::new(x, y, z), hit.outward_normal)
        })
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(
        (after_support - before_support - 8.0).abs() < 1.0e-6,
        "selected face moved by {} mm along {:?}",
        after_support - before_support,
        hit.outward_normal
    );
    assert!(harness.state().push_pull.face_offset_evaluation.is_none());
    assert!(
        harness
            .state()
            .gesture
            .drag
            .get::<PushPullAnchor>()
            .is_none()
    );
}

#[test]
fn idle_preview_coalesces_in_flight_changes_and_confirms_latest_distance() {
    let mut app = prism(
        &[[0.0, 0.0], [40.0, 0.0], [8.0, 30.0]],
        Transform::identity(),
    );
    select(&mut app, 0);
    let context = egui::Context::default();
    let revision = app.document_revision();
    let steps = app.undo_step_count();
    let target = app.selection.primary.clone().unwrap();
    let face = app.selected_planar_face(&target).unwrap();
    app.set_push_pull_distance_input("2");
    assert!(app.start_preview());
    app.push_pull.face_offset_preview_due = Some(Instant::now());
    app.poll_face_offset_evaluation(&context);
    let first_source = app
        .push_pull
        .face_offset_evaluation
        .as_ref()
        .unwrap()
        .source
        .clone();
    assert!(
        app.push_pull
            .face_offset_evaluation
            .as_ref()
            .unwrap()
            .task
            .is_some()
    );
    for distance in [3, 5, -1, 4] {
        app.set_push_pull_distance_input(distance.to_string());
        assert!(app.start_preview());
        app.begin_face_offset_evaluation();
        assert_eq!(
            app.push_pull
                .face_offset_evaluation
                .as_ref()
                .unwrap()
                .source,
            first_source,
            "pointer motion must not replace an in-flight worker"
        );
        assert!(
            app.face_offset_preview_package(TEST_PRISM_DEFINITION)
                .is_none()
        );
    }
    // The confirmation commits the latest distance, never the one the stale
    // worker was evaluating.
    assert!(app.confirm_preview_and_wait(), "{}", app.digest);
    assert!(app.document_revision() > revision);
    assert_eq!(app.undo_step_count(), steps + 1);
    let support = package(&app)
        .vertices()
        .iter()
        .map(|v| {
            let [x, y, z] = v.position_mm;
            dot(Vec3::new(x, y, z) - face.origin, face.normal)
        })
        .fold(f64::NEG_INFINITY, f64::max);
    assert!((support - 4.0).abs() < 1.0e-6, "latest offset: {support}");
}

#[test]
fn ready_preview_is_hidden_after_direction_change_and_cancel_is_non_mutating() {
    let mut app = prism(
        &[[0.0, 0.0], [40.0, 0.0], [8.0, 30.0]],
        Transform::identity(),
    );
    select(&mut app, 0);
    let digest = app.canonical_digest();
    let steps = app.undo_step_count();
    app.set_push_pull_distance_input("2");
    assert!(app.start_preview());
    wait_preview(&mut app);
    let first = app
        .face_offset_preview_package(TEST_PRISM_DEFINITION)
        .unwrap();
    app.set_push_pull_distance_input("-2");
    assert!(app.start_preview());
    assert!(
        app.face_offset_preview_package(TEST_PRISM_DEFINITION)
            .is_none()
    );
    app.push_pull.face_offset_preview_due = Some(Instant::now());
    app.poll_face_offset_evaluation(&egui::Context::default());
    wait_preview(&mut app);
    let second = app
        .face_offset_preview_package(TEST_PRISM_DEFINITION)
        .unwrap();
    assert_ne!(first.result_fingerprint(), second.result_fingerprint());
    app.cancel_preview();
    assert!(app.push_pull.face_offset_preview_due.is_none());
    assert!(app.push_pull.face_offset_evaluation.is_none());
    assert_eq!(app.canonical_digest(), digest);
    assert_eq!(app.undo_step_count(), steps);
}

#[test]
fn failed_cancelled_or_stale_face_offset_never_changes_document() {
    let mut app = prism(
        &[[0.0, 0.0], [40.0, 0.0], [8.0, 30.0]],
        Transform::identity(),
    );
    select(&mut app, 0);
    let digest = app.canonical_digest();
    let steps = app.undo_step_count();
    app.set_push_pull_distance_input("2");
    assert!(app.start_preview());
    wait_preview(&mut app);
    app.tool_preview
        .get_mut::<EphemeralBoxPreview>()
        .unwrap()
        .plan
        .source
        .topological_reference
        .as_mut()
        .unwrap()
        .producer_element_id
        .push_str("-tampered");
    assert!(!app.confirm_preview_and_wait());
    assert_eq!(app.canonical_digest(), digest);
    app.cancel_preview();
    select(&mut app, 0);
    app.set_push_pull_distance_input("2");
    assert!(app.start_preview());
    app.cancel_preview();
    assert_eq!(app.canonical_digest(), digest);
    assert_eq!(app.undo_step_count(), steps);
    select(&mut app, 0);
    app.headless_force_exact_worker_path("missing-exact-worker.exe");
    app.set_push_pull_distance_input("2");
    assert!(app.start_preview());
    assert!(!app.confirm_preview_and_wait());
    let context = egui::Context::default();
    let deadline = Instant::now() + Duration::from_secs(60);
    while app
        .push_pull
        .face_offset_evaluation
        .as_ref()
        .unwrap()
        .task
        .is_some()
    {
        assert!(Instant::now() < deadline);
        app.poll_face_offset_evaluation(&context);
        std::thread::sleep(Duration::from_millis(5));
    }
    // The digest names why, in the window's language, instead of a fixed
    // English sentence.
    assert_eq!(app.digest, push_pull_refused(&app, "error-exact-no-result"));
    assert!(!app.confirm_preview_and_wait());
    assert_eq!(app.canonical_digest(), digest);
    assert_eq!(app.undo_step_count(), steps);
}

/// The status line of a Push/Pull not made for the reason `key`, in the window's language.
fn push_pull_refused(app: &KetchupApp, key: &str) -> String {
    app.catalog.format(
        "digest-push-pull-exact-failed",
        &BTreeMap::from([("reason", app.catalog.text(key))]),
    )
}

/// Review 2026-12-23 og, SE-16: a face the kernel cannot move says so in the window's
/// language; the kernel's own words stay the cause for the log.
#[test]
fn a_face_moved_too_far_is_refused_in_the_language_of_the_window() {
    let mut app = prism(
        &[[0.0, 0.0], [40.0, 0.0], [8.0, 30.0]],
        Transform::identity(),
    );
    app.catalog = LocaleCatalog::slovak();
    let digest = app.canonical_digest();
    select(&mut app, 0);
    app.set_push_pull_distance_input("-60");
    assert!(app.start_preview(), "{}", app.digest);
    assert!(!app.confirm_preview_and_wait());
    assert_eq!(app.digest, push_pull_refused(&app, "error-exact-face"));
    assert_eq!(app.canonical_digest(), digest);

    let snapshot = (app.push_pull.smart_proposal.as_ref())
        .and_then(|proposal| proposal.preview(&app.document))
        .expect("the preview stays open");
    let mut candidate = ExactCandidate::start(&app, snapshot, TEST_PRISM_DEFINITION)
        .unwrap()
        .expect("the part has a feature");
    assert!(candidate.finish(Some(CONFIRMATION_WAIT)));
    let failure = candidate
        .failure
        .take()
        .expect("the kernel refuses it again");
    let refusal = app.exact_refusal(&candidate, failure);
    assert_eq!(refusal.reason_text(), app.catalog.text("error-exact-face"));
    let causes = refusal.causes().join(" ");
    assert!(causes.contains("Bnd_Box is void"), "{causes}");
}

/// The preview of a typed Push/Pull whose exact offset timed out, stored as
/// the poll stores a worker that did not answer in time (forced here, not by
/// load).
fn timed_out_preview(distance: &str) -> KetchupApp {
    let mut app = prism(
        &[[0.0, 0.0], [40.0, 0.0], [8.0, 30.0]],
        Transform::identity(),
    );
    select(&mut app, 0);
    app.active_tool = ActiveTool::PushPull;
    app.value_box.input = distance.into();
    app.set_push_pull_distance_input(distance);
    assert!(app.start_preview());
    app.begin_face_offset_evaluation();
    let evaluation = app.push_pull.face_offset_evaluation.as_mut().unwrap();
    evaluation.task = None;
    evaluation.ready = false;
    evaluation.failure = Some(
        Rejection::new("push_pull.exact_evaluation", RejectionPhase::Evaluation)
            .reason("the exact evaluation stopped without an answer")
            .caused_by(ketchup_application::evaluation::ExactEvaluationError::TimedOut),
    );
    app
}

fn poll_until(app: &mut KetchupApp, done: impl Fn(&KetchupApp) -> bool) {
    let context = egui::Context::default();
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done(app) {
        assert!(Instant::now() < deadline, "{}", app.digest);
        app.poll_face_offset_evaluation(&context);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Review TST-1: Enter on a typed Push/Pull whose exact preview timed out did
/// nothing but say "nothing to apply", so the edit was lost on a slow PC. Enter
/// now evaluates the offset again and commits it.
#[test]
fn enter_after_a_timed_out_face_offset_preview_evaluates_again_and_commits() {
    let mut app = timed_out_preview("2");
    let revision = app.document_revision();
    let steps = app.undo_step_count();
    let face = app
        .selected_planar_face(&app.selection.primary.clone().unwrap())
        .unwrap();
    assert!(app.apply_value_and_wait(), "{}", app.digest);
    assert_ne!(app.digest, app.catalog.text("digest-nothing-to-apply"));
    assert!(app.document_revision() > revision, "Enter commits it");
    assert_eq!(app.undo_step_count(), steps + 1);
    let support = package(&app)
        .vertices()
        .iter()
        .map(|v| {
            let [x, y, z] = v.position_mm;
            dot(Vec3::new(x, y, z) - face.origin, face.normal)
        })
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(
        (support - 2.0).abs() < 1.0e-6,
        "committed offset: {support}"
    );
}

/// Review TST-1: when the second evaluation fails as well, Enter is refused
/// visibly: the digest names why and the document stays as it was.
#[test]
fn enter_after_a_timed_out_face_offset_preview_that_fails_again_says_why() {
    let mut app = timed_out_preview("2");
    let digest = app.canonical_digest();
    let steps = app.undo_step_count();
    app.headless_force_exact_worker_path("missing-exact-worker.exe");
    assert!(!app.apply_value_and_wait(), "{}", app.digest);
    assert_eq!(app.digest, push_pull_refused(&app, "error-exact-no-result"));
    assert_eq!(app.canonical_digest(), digest);
    assert_eq!(app.undo_step_count(), steps);
}

/// Review TST-4 (capstone_chain:215/242): a typed Push/Pull on an exact face
/// commits on Enter even while its preview is still being evaluated, and the
/// pushed face stays selected as a box face does, so Escape clears it first.
#[test]
fn enter_on_an_exact_face_commits_and_keeps_the_pushed_face_selected() {
    let mut app = prism(
        &[[0.0, 0.0], [40.0, 0.0], [8.0, 30.0]],
        Transform::identity(),
    );
    select(&mut app, 0);
    app.active_tool = ActiveTool::PushPull;
    let face = app
        .selected_planar_face(&app.selection.primary.clone().unwrap())
        .unwrap();
    let revision = app.document_revision();
    let steps = app.undo_step_count();
    app.value_box.input = "3".into();
    assert!(app.apply_value_and_wait(), "{}", app.digest);
    assert!(app.document_revision() > revision, "Enter commits it");
    assert_eq!(app.undo_step_count(), steps + 1);

    let selected = app
        .selection
        .primary
        .clone()
        .expect("pushed face stays selected");
    assert!(matches!(selected.element, ElementId::TopologicalFace(_)));
    let moved = app.selected_planar_face(&selected).unwrap();
    assert!(dot(moved.normal, face.normal) > 1.0 - 1.0e-9);
    let travel = dot(moved.origin - face.origin, face.normal);
    assert!(
        (travel - 3.0).abs() < 1.0e-6,
        "selected face travelled {travel}"
    );

    // A value typed straight after corrects that Push/Pull, as on a box.
    app.value_box.input = "5".into();
    assert!(app.apply_value_and_wait(), "{}", app.digest);
    assert_eq!(
        app.undo_step_count(),
        steps + 1,
        "a correction, not a second step"
    );
    let support = package(&app)
        .vertices()
        .iter()
        .map(|v| {
            let [x, y, z] = v.position_mm;
            dot(Vec3::new(x, y, z) - face.origin, face.normal)
        })
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(
        (support - 5.0).abs() < 1.0e-6,
        "corrected offset: {support}"
    );
    let selected = app.selection.primary.clone().expect("still selected");
    let moved = app.selected_planar_face(&selected).unwrap();
    let travel = dot(moved.origin - face.origin, face.normal);
    assert!(
        (travel - 5.0).abs() < 1.0e-6,
        "selected face travelled {travel}"
    );
}
