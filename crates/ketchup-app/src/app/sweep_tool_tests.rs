//! The part Sweep previews is none of the document's yet; both ways to paint show it.
use super::*;
use ketchup_model::document::ProfileSegment;

/// An outline of 20 x 20 mm at the origin and, as another part, a line 50 mm straight up from
/// it, which Sweep has both been given.
fn upright_post() -> (KetchupApp, DefinitionId) {
    let mut app = KetchupApp::new();
    app.connect_exact_worker(crate::tests::exact_worker_executable())
        .unwrap();
    let corners = vec![[-10.0, -10.0], [10.0, -10.0], [10.0, 10.0], [-10.0, 10.0]];
    assert!(app.create_closed_polyline(corners));
    let turned_up = [
        1.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let path = [
        CanonicalCommand::CreateDefinition {
            id: DefinitionId(50),
            name: "Path".to_owned(),
        },
        CanonicalCommand::CreateFeature {
            id: FeatureId(50),
            definition_id: DefinitionId(50),
            name: "Path".to_owned(),
            kind: FeatureKind::Profile {
                segments: vec![ProfileSegment::Line {
                    start_mm: [0.0, 0.0],
                    end_mm: [0.0, 50.0],
                }],
                closed: false,
            },
        },
        CanonicalCommand::CreateOccurrence {
            id: OccurrenceId(50),
            definition_id: DefinitionId(50),
            name: "Path".to_owned(),
            transform: Transform::from_matrix(turned_up).unwrap(),
            parent: None,
            tags: Default::default(),
            visible: true,
        },
    ];
    assert!(app.commit_batch(&CommandBatch::new(path.to_vec())));
    // The outline is what was drawn last and is selected.
    app.dispatch_command(AppCommand::Sweep);
    app.take_path_pick(PathSource::Lines(InstancePath::root(OccurrenceId(50))));
    let preview = app.tool_preview.get::<SweepPreview>().expect("a preview");
    let made = preview.definition_id;
    app.start_live_preview_now();
    app.wait_for_live_preview();
    assert!((app.live_preview_volume_mm3().unwrap() - 20_000.0).abs() < 1e-3);
    (app, made)
}

#[test]
fn both_scenes_show_the_part_previewed_until_the_path_is_dropped() {
    const VIEWPORT: Rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(1000.0, 700.0));
    let (mut app, made) = upright_post();
    let painted = |app: &mut KetchupApp| {
        let faces = app.project_viewport_scene(VIEWPORT, false).faces;
        faces
            .iter()
            .any(|face| face.selection.definition_id == made && face.previewed)
    };
    assert!(painted(&mut app));
    assert!(app.step_back_in_sweep());
    assert!(!painted(&mut app));

    let (mut app, _) = upright_post();
    app.enable_headless_instanced_scene();
    // The box of a new document is 20 mm high.
    let tops = |app: &mut KetchupApp| {
        let scene = app.project_viewport_scene(VIEWPORT, false);
        let plan = scene.scene_plan.expect("the GPU draws the scene");
        let batches = plan.batches().iter();
        let points = batches.flat_map(|batch| batch.geometry.edge_segments().flatten());
        points.fold(f32::MIN, |top, [_, _, z]| top.max(z))
    };
    assert!((tops(&mut app) - 50.0).abs() < 1e-3);
    assert!(app.step_back_in_sweep());
    assert!((tops(&mut app) - 20.0).abs() < 1e-3);
}

#[test]
fn in_an_opened_component_sweep_and_offset_say_to_leave_it() {
    let (mut app, _) = upright_post();
    let tools = [AppCommand::Sweep, AppCommand::PlanarOffset];
    assert!(tools.iter().all(|tool| app.command_enabled(*tool)));
    app.selection.edit_context = vec![EditContext::Definition {
        definition_id: DefinitionId(1),
        instance_path: InstancePath::root(OccurrenceId(1)),
    }];
    let why = app.catalog.text("command-unavailable-open-component");
    for tool in tools {
        assert!(!app.command_enabled(tool));
        assert_eq!(app.command_unavailable_reason(tool), why);
    }
}
