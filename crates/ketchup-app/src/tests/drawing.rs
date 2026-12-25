//! Drawing profiles and Push/Pull.

use super::*;
use crate::length_input::DecimalSeparator;

#[test]
fn new_document_starts_empty_without_an_inactive_tool_preview() {
    let mut app = KetchupApp::new();
    app.begin_helix_tool();
    assert!(!app.helix_preview_points().is_empty());

    app.new_document();

    let snapshot = app.document.current();
    assert_eq!(snapshot.definitions().count(), 0);
    assert_eq!(snapshot.occurrences().count(), 0);
    assert_eq!(snapshot.features().count(), 0);
    assert_eq!(app.document.visible_undo_steps(), 0);
    assert!(app.helix_preview_points().is_empty());
    assert_eq!(app.active_tool, ActiveTool::Select);
}

/// Review 2026-11-04 UI-140: New rebuilt the window and copied back a list of
/// its settings that missed the decimal separator, whether to remember the
/// language and the dock page. On Slovak or Czech Windows `12,5` was refused
/// after New. New starts a document; the window keeps its settings.
#[test]
fn new_keeps_the_windows_decimal_separator_language_choice_and_dock_page() {
    let mut app = KetchupApp::new();
    app.window.decimal = DecimalSeparator::Comma;
    app.window.remember_language = true;
    app.window.dock_tab = Some(crate::DockTab::Views);

    app.new_document();

    assert_eq!(app.window.decimal, DecimalSeparator::Comma);
    assert_eq!(
        parse_distance_mm("12,5", app.window.decimal),
        Some(12.5),
        "a comma is still the decimal separator"
    );
    assert!(
        app.window.remember_language,
        "the language choice is still saved"
    );
    assert_eq!(app.window.dock_tab, Some(crate::DockTab::Views));
}

/// Review 2026-11-04 r19 (P3): New still copied back a hand-written list of the
/// window's settings, and the theme was not on it, so New went back to Graphite.
/// Every setting is changed from its default here; the destructuring names each
/// field, so a setting added to the window does not build until it is checked.
#[test]
fn new_keeps_every_setting_of_the_window() {
    let mut app = KetchupApp::new();
    app.set_theme(ThemeKind::Paper);
    app.window.background_brightness = [10, -20, 30, -40];
    app.window.ortho = true;
    app.window.lineweights = false;
    app.window.thin_black_edges = true;
    app.window.dimension.scale = 100.0;
    app.window.decimal = DecimalSeparator::Comma;
    app.window.remember_language = true;
    app.window.panes = crate::app_state::Panes {
        outliner_visible: false,
        tags_visible: false,
        dimensions_visible: false,
        manual_cad_tools_visible: true,
        shortcuts_open: true,
        about_open: true,
        dock_collapsed: true,
    };
    app.window.dock_tab = Some(crate::DockTab::Views);
    app.window.recent.add(Path::new("dom.ketchup")).unwrap();
    let recent_files = app.window.recent.files().to_vec();
    let mut app = app.with_written_drawings(Path::new("drawings.txt"));
    app.window.btlx_settings = Some(crate::recent_files::user_settings::SettingsFile::at(
        "btlx.txt".into(),
    ));
    app.window.btlx.largest_drill_mm = 20.0;
    app.window.display_settings = Some(crate::recent_files::user_settings::SettingsFile::at(
        "display.txt".into(),
    ));
    app.window.styles.linetypes.push((
        "PLOT".to_owned(),
        ketchup_model::underlay::linetypes::Linetype {
            description: String::new(),
            pattern: vec![10.0, -5.0],
        },
    ));

    app.new_document();

    let crate::app_state::WindowSettings {
        theme,
        background_brightness,
        ortho,
        lineweights,
        thin_black_edges,
        dimension,
        decimal,
        remember_language,
        panes,
        dock_tab,
        recent,
        written_drawings,
        btlx,
        btlx_settings,
        btlx_saving: _,
        display_settings,
        display_saving: _,
        styles,
    } = &app.window;
    assert!(written_drawings.is_some());
    assert_eq!(
        styles.linetypes.first().map(|(name, _)| name.as_str()),
        Some("PLOT"),
        "File > New keeps the style library"
    );
    assert!(btlx_settings.is_some());
    assert!(display_settings.is_some());
    assert_eq!(
        btlx.largest_drill_mm, 20.0,
        "File > New keeps the BTLx options"
    );
    assert_eq!(*theme, ThemeKind::Paper);
    assert_eq!(*background_brightness, [10, -20, 30, -40]);
    assert!(*ortho);
    assert!(!*lineweights);
    assert!(*thin_black_edges);
    assert_eq!(
        dimension.scale, 100.0,
        "File > New keeps the dimension style"
    );
    assert_eq!(*decimal, DecimalSeparator::Comma);
    assert!(*remember_language);
    let crate::app_state::Panes {
        outliner_visible,
        tags_visible,
        dimensions_visible,
        manual_cad_tools_visible,
        shortcuts_open,
        about_open,
        dock_collapsed,
    } = *panes;
    assert_eq!(
        [outliner_visible, tags_visible, dimensions_visible],
        [false; 3]
    );
    assert_eq!(
        [
            manual_cad_tools_visible,
            shortcuts_open,
            about_open,
            dock_collapsed
        ],
        [true; 4]
    );
    assert_eq!(*dock_tab, Some(crate::DockTab::Views));
    assert_eq!(recent.files(), recent_files);
}

/// After New the window keeps no evaluation of the program it showed before.
#[test]
fn a_new_document_lets_go_of_the_old_program_evaluation() {
    let mut app = KetchupApp::new();
    app.apply_program_source(
        ketchup_model::document::RuleProgramSource {
            variants: Default::default(),
            file_name: "dom.star".into(),
            source: "box(\"stena\", (3000, 160, 2500))\n".into(),
            overrides: BTreeMap::new(),
        },
        true,
    )
    .unwrap();
    let mut harness = egui_kittest::Harness::builder()
        .with_size(Vec2::new(1200.0, 800.0))
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.run_steps(2);
    assert!(harness.state().program_evaluations.holds_any());

    harness.state_mut().new_document();
    harness.run_steps(2);
    assert!(!harness.state().program_evaluations.holds_any());
}

#[test]
fn creating_a_second_box_has_stable_identity_and_undo_redo_visibility() {
    let mut app = KetchupApp::new();
    assert_eq!(app.active_box_count(), 1);

    assert!(app.create_box());
    assert_eq!(app.active_box_count(), 2);
    let created = app.selected_reference().unwrap();
    assert_eq!(created.definition_id, DefinitionId(2));
    assert_eq!(created.instance_path, InstancePath::root(OccurrenceId(2)));
    assert_eq!(app.box_height_mm(created.definition_id), Some(20.0));

    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
    let second_top = app.project(Vec3::new(125.0, 85.0, 20.0), rect);
    let picked = app.exact_pick_at_screen(second_top, rect).unwrap();
    assert_eq!(picked.definition_id, DefinitionId(2));
    assert_eq!(picked.instance_path, InstancePath::root(OccurrenceId(2)));

    assert!(app.undo());
    assert_eq!(app.active_box_count(), 1);
    assert_eq!(app.selected_reference(), None);

    assert!(app.redo());
    assert_eq!(app.active_box_count(), 2);
}

#[test]
fn push_pull_drag_is_signed_along_the_face_normal() {
    let drag = PushPullDrag {
        source_document_id: DocumentId(1),
        source_revision: 0,
        source_digest: String::new(),
        selection: SelectionId {
            definition_id: INITIAL_BOX_DEFINITION,
            instance_path: InstancePath::root(OccurrenceId(1)),
            element: ElementId::Face {
                axis: Axis::Z,
                side: Side::Maximum,
            },
        },
        pointer_start: Pos2::new(100.0, 100.0),
        extent_start_mm: 20.0,
        screen_normal: Vec2::new(1.0, 0.0),
        pixels_per_mm: 2.0,
    };

    assert_eq!(
        push_pull_distance_from_pointer(&drag, Pos2::new(120.0, 100.0), true),
        10.0
    );
    assert_eq!(
        push_pull_distance_from_pointer(&drag, Pos2::new(80.0, 100.0), true),
        -10.0
    );
    assert_eq!(
        push_pull_distance_from_pointer(&drag, Pos2::new(115.0, 100.0), true),
        7.5
    );
    assert_eq!(
        push_pull_distance_from_pointer(&drag, Pos2::new(119.2, 100.0), true),
        10.0
    );
    assert_eq!(
        push_pull_distance_from_pointer(&drag, Pos2::new(115.0, 100.0), false),
        7.5
    );

    let profile_drag = PushPullDrag {
        extent_start_mm: 0.0,
        ..drag
    };
    assert_eq!(
        push_pull_distance_from_pointer(&profile_drag, Pos2::new(80.0, 100.0), true),
        -10.0
    );
}

#[test]
fn push_pull_distance_accepts_units_and_moves_inward() {
    let mut app = KetchupApp::new();
    select_initial_top_face(&mut app);
    app.set_push_pull_distance_input("-5 mm");

    assert!(app.start_preview());
    assert_eq!(
        app.tool_preview
            .get::<EphemeralBoxPreview>()
            .unwrap()
            .plan
            .preview_box
            .size_mm
            .z,
        15.0
    );
    assert!(app.confirm_preview());
    assert_eq!(app.document_height_mm(), 15.0);
    assert!(app.undo());
    assert_eq!(app.document_height_mm(), 20.0);
}

#[test]
fn push_pull_minimum_side_keeps_the_opposite_face_fixed() {
    let mut app = KetchupApp::new();
    app.selection.primary = Some(SelectionId {
        definition_id: INITIAL_BOX_DEFINITION,
        instance_path: InstancePath::root(OccurrenceId(1)),
        element: ElementId::Face {
            axis: Axis::X,
            side: Side::Minimum,
        },
    });
    let old_maximum = app.active_boxes()[0].origin_mm.x + app.active_boxes()[0].size_mm.x;

    app.set_push_pull_distance_input("30");
    assert!(app.start_preview());
    let preview = app
        .tool_preview
        .get::<EphemeralBoxPreview>()
        .unwrap()
        .plan
        .preview_box
        .clone();
    assert_eq!(preview.origin_mm.x, -30.0);
    assert_eq!(preview.size_mm.x, 130.0);
    assert_eq!(preview.origin_mm.x + preview.size_mm.x, old_maximum);

    assert!(app.confirm_preview());
    assert_eq!(app.active_boxes()[0], preview);
    assert!(app.undo());
    assert_eq!(
        app.active_boxes()[0].origin_mm.x + app.active_boxes()[0].size_mm.x,
        old_maximum
    );
    assert_eq!(app.active_boxes()[0].size_mm.x, 100.0);
}

#[test]
fn push_pull_uses_the_projected_feature_pair_and_preserves_local_profile_origin() {
    let mut app = KetchupApp::new();
    let offset_points = vec![[10.0, 20.0], [110.0, 20.0], [110.0, 80.0], [10.0, 80.0]];
    let unrelated_points = vec![[1.0, 1.0], [2.0, 1.0], [2.0, 2.0], [1.0, 2.0]];
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetProfilePoints {
                id: FeatureId(1),
                points_mm: offset_points,
            },
            CanonicalCommand::CreateFeature {
                id: FeatureId(3),
                definition_id: INITIAL_BOX_DEFINITION,
                name: "Unrelated profile".to_owned(),
                kind: FeatureKind::polygon(&unrelated_points),
            },
        ]))
        .unwrap();
    let selection = SelectionId {
        definition_id: INITIAL_BOX_DEFINITION,
        instance_path: InstancePath::root(OccurrenceId(1)),
        element: ElementId::Face {
            axis: Axis::X,
            side: Side::Maximum,
        },
    };
    app.selection.primary = Some(selection.clone());
    let item = app.active_boxes()[0].clone();
    assert_eq!(item.profile_feature_id, FeatureId(1));
    assert_eq!(item.extrusion_feature_id, Some(FeatureId(2)));
    assert_eq!(item.origin_mm, Vec3::new(10.0, 20.0, 0.0));
    assert!(
        push_pull_batch(
            &app.document.current(),
            &SelectionId {
                definition_id: DefinitionId(999),
                ..selection
            },
            &item,
            None,
            PushPullAmount {
                distance_mm: 50.0,
                new_extent_mm: 150.0,
                source_token: "150".to_owned(),
            },
            &app.catalog,
        )
        .is_err()
    );

    app.set_push_pull_distance_input("50");
    assert!(app.start_preview());
    assert!(app.confirm_preview());
    let snapshot = app.document.current();
    let Some(points_mm) = snapshot
        .feature(FeatureId(1))
        .unwrap()
        .kind()
        .polygon_points()
    else {
        panic!("linked profile must remain a profile");
    };
    assert_eq!(
        points_mm,
        vec![[10.0, 20.0], [160.0, 20.0], [160.0, 80.0], [10.0, 80.0]]
    );
    let Some(points_mm) = snapshot
        .feature(FeatureId(3))
        .unwrap()
        .kind()
        .polygon_points()
    else {
        panic!("unrelated feature must remain a profile");
    };
    assert_eq!(points_mm, unrelated_points);
}

#[test]
fn push_pull_preview_fails_closed_after_the_source_revision_changes() {
    let mut app = KetchupApp::new();
    select_initial_top_face(&mut app);
    app.set_push_pull_distance_input("5");
    assert!(app.start_preview());
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceTransform {
                id: OccurrenceId(1),
                transform: Transform::from_translation(10.0, 0.0, 0.0).unwrap(),
            },
        ]))
        .unwrap();
    let current = app.active_boxes()[0].clone();
    assert!(!app.has_preview());
    assert_eq!(app.render_box(current.clone()), current);
    assert!(!app.confirm_preview());
}

#[test]
fn pulling_a_face_writes_the_length_a_person_would_not_float_noise() {
    let mut app = KetchupApp::new();
    let extent = |app: &KetchupApp| {
        app.document
            .current()
            .features()
            .find_map(|feature| match feature.kind() {
                FeatureKind::Pad(PadSpec {
                    extent: FeatureExtent::Blind(extent),
                    ..
                }) => Some(extent.clone()),
                _ => None,
            })
            .unwrap()
    };
    let start = extent(&app).millimetres();
    // 120.1 + 13.2 is 133.29999999999998 in floating point.
    for distance in [120.1 - start, 13.2] {
        select_initial_top_face(&mut app);
        app.set_push_pull_distance_input(distance.to_string());
        assert!(app.start_preview(), "{}", app.digest);
        assert!(app.confirm_preview(), "{}", app.digest);
    }
    let extent = extent(&app);
    assert_eq!(
        (extent.source_token(), extent.millimetres()),
        ("133.3", 133.3)
    );
}

#[test]
fn the_preview_check_holds_frame_after_frame_and_drops_when_the_selection_moves_on() {
    let mut app = KetchupApp::new();
    select_initial_top_face(&mut app);
    app.set_push_pull_distance_input("5");
    assert!(app.start_preview());
    for _ in 0..3 {
        assert!(app.has_preview());
    }

    app.selection.groups = BTreeSet::from([GroupId(7)]);
    assert!(!app.has_preview());
    app.selection.groups.clear();
    assert!(app.has_preview());
}

#[test]
fn rectangle_drag_preview_preserves_signed_bounds_until_release() {
    let mut app = KetchupApp::new();
    app.new_document();
    assert!(
        app.complete_rectangle_sketch(Vec3::new(-20.0, -15.0, 7.0), Vec3::new(20.0, 15.0, 7.0),)
    );
    let profile = app.active_boxes()[0].clone();
    let digest = app.canonical_digest();
    let steps = app.undo_step_count();
    app.dispatch_command(AppCommand::PushPull);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(Vec2::new(1600.0, 1000.0))
        .with_step_dt(1.0 / 60.0)
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.step();
    let pointer = harness
        .state()
        .viewport_position(Vec3::new(0.0, 0.0, 7.0))
        .unwrap();
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(pointer));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: pointer,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    let drag = harness.state().gesture.drag.get::<PushPullDrag>().unwrap();
    let screen_delta = drag.screen_normal * drag.pixels_per_mm;
    let mut release = pointer;
    for distance in [15.0_f64, -20.0, 10.0, -30.0] {
        release = pointer + screen_delta * distance as f32;
        harness
            .input_mut()
            .events
            .push(egui::Event::PointerMoved(release));
        harness.step();
        let state = harness.state();
        assert!(state.has_preview());
        assert_eq!(state.canonical_digest(), digest);
        let rendered = state.render_box(profile.clone());
        let mut expected = profile.clone();
        expected.origin_mm.z += distance.min(0.0);
        expected.size_mm.z = distance.abs();
        assert_eq!(rendered.origin_mm, expected.origin_mm);
        assert_eq!(rendered.size_mm, expected.size_mm);
        let rect = state.viewport_rect().unwrap();
        let projected = box_corners(expected.size_mm.x, expected.size_mm.y, expected.size_mm.z)
            .map(|point| state.project(point + expected.origin_mm, rect));
        assert!(
            box_faces()
                .into_iter()
                .filter(|face| matches!(
                    face.element,
                    ElementId::Face {
                        axis: Axis::X | Axis::Y,
                        ..
                    }
                ))
                .any(|face| {
                    let points = face.corners.map(|index| projected[index]).to_vec();
                    crate::viewport_feedback::output_has_fill(
                        &harness.output().shapes,
                        &points,
                        |fill| fill != Color32::TRANSPARENT,
                    )
                }),
            "painted side walls must span the signed interval, not its positive mirror"
        );
    }
    let preview = harness.state().render_box(profile);
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: release,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    while harness.state().confirmation_running() {
        harness.step();
    }
    let committed = harness.state().active_boxes()[0].clone();
    assert_eq!(committed.origin_mm, preview.origin_mm);
    assert_eq!(committed.size_mm, preview.size_mm);
    assert_eq!(harness.state().undo_step_count(), steps + 1);
    assert!(harness.state_mut().undo());
    assert_eq!(harness.state().canonical_digest(), digest);
}

#[test]
fn rectangle_sketch_creates_a_profile_then_push_pull_adds_the_extrusion() {
    let mut app = KetchupApp::new();

    assert!(
        app.complete_rectangle_sketch(Vec3::new(40.0, 25.0, 0.0), Vec3::new(-10.0, -5.0, 0.0),)
    );
    assert_eq!(app.active_box_count(), 2);
    let profile = app.active_boxes()[1].clone();
    assert_eq!(profile.origin_mm, Vec3::new(-10.0, -5.0, 0.0));
    assert_eq!(profile.size_mm, Vec3::new(50.0, 30.0, 0.0));
    assert_eq!(profile.extrusion_feature_id, None);
    let profile_digest = app.canonical_digest();

    app.set_push_pull_distance_input("30");
    assert!(app.start_preview());
    assert!(app.confirm_preview());
    let solid = app.active_boxes()[1].clone();
    assert_eq!(solid.size_mm, Vec3::new(50.0, 30.0, 30.0));
    assert!(solid.extrusion_feature_id.is_some());

    assert!(app.undo());
    assert_eq!(app.canonical_digest(), profile_digest);
    assert_eq!(app.active_boxes()[1].size_mm.z, 0.0);

    app.set_push_pull_distance_input("-30");
    assert!(app.start_preview());
    assert_eq!(
        app.tool_preview
            .get::<EphemeralBoxPreview>()
            .unwrap()
            .plan
            .preview_box
            .origin_mm
            .z,
        -30.0
    );
    let rendered = app.render_box(app.active_boxes()[1].clone());
    assert_eq!(
        rendered.origin_mm.z, -30.0,
        "viewport preview must extend below the profile"
    );
    assert_eq!(rendered.size_mm.z, 30.0);
    assert!(app.confirm_preview());
    assert_eq!(app.active_boxes()[1].origin_mm, rendered.origin_mm);
    assert_eq!(app.active_boxes()[1].size_mm, rendered.size_mm);
    assert_eq!(app.active_boxes()[1].size_mm.z, 30.0);
    assert!(app.undo());
    assert_eq!(app.canonical_digest(), profile_digest);
    assert!(app.redo());
    assert_eq!(app.active_boxes()[1].origin_mm.z, -30.0);
}

#[test]
fn push_pull_prioritizes_a_standalone_rectangle_over_an_occluding_solid() {
    let mut app = KetchupApp::new();
    assert!(app.complete_rectangle_sketch(Vec3::new(40.0, 25.0, 0.0), Vec3::new(10.0, 5.0, 0.0),));
    let profile = app
        .active_boxes()
        .into_iter()
        .find(|item| item.extrusion_feature_id.is_none())
        .unwrap();
    select_initial_top_face(&mut app);
    app.dispatch_command(AppCommand::PushPull);

    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1_000.0, 800.0));
    let pointer = app.project(Vec3::new(25.0, 15.0, 0.0), rect);
    app.update_viewport_inference(Some(pointer), rect);

    assert!(
        app.hovered_overlap_choice()
            .is_some_and(|(index, count)| index == 0 && count >= 2)
    );
    assert_eq!(
        app.hovered_selection()
            .map(|selection| &selection.instance_path),
        Some(&profile.instance_path)
    );
    assert_eq!(
        app.push_pull_pointer_target()
            .map(|selection| selection.instance_path),
        Some(profile.instance_path)
    );
}

#[test]
fn a_pocket_in_the_document_keeps_an_editable_depth_as_canonical_undo_steps() {
    let mut app = KetchupApp::new();
    app.selection.select_exact(
        SelectionId {
            definition_id: INITIAL_BOX_DEFINITION,
            instance_path: InstancePath::root(OccurrenceId(1)),
            element: ElementId::Face {
                axis: Axis::Z,
                side: Side::Maximum,
            },
        },
        false,
    );
    let original_digest = app.canonical_digest();
    assert!(
        !app.set_selected_pocket_depth(12.0),
        "the box has no pocket yet"
    );
    assert_eq!(app.canonical_digest(), original_digest);

    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateFeature {
                id: FeatureId(3),
                definition_id: INITIAL_BOX_DEFINITION,
                name: "Pocket profile".to_owned(),
                kind: FeatureKind::polygon(&[
                    [20.0, 15.0],
                    [50.0, 15.0],
                    [50.0, 35.0],
                    [20.0, 35.0],
                ]),
            },
            CanonicalCommand::CreateFeature {
                id: FeatureId(4),
                definition_id: INITIAL_BOX_DEFINITION,
                name: "Pocket".to_owned(),
                kind: FeatureKind::pocket(
                    FeatureId(2),
                    FeatureId(3),
                    Dimension::new("8", 8.0).unwrap(),
                ),
            },
        ]))
        .unwrap();
    let pocketed_digest = app.canonical_digest();
    let steps = app.document.visible_undo_steps();

    assert!(app.set_selected_pocket_depth(12.0));
    assert_eq!(app.document.visible_undo_steps(), steps + 1);
    assert!(matches!(
        app.document.current().feature(FeatureId(4)).unwrap().kind(),
        FeatureKind::Pad(PadSpec { profile: PadProfile::Feature(_), extent: FeatureExtent::Blind(depth), operation: PadOperation::Cut { .. }, .. }) if depth.millimetres() == 12.0
    ));
    assert!(app.undo());
    assert_eq!(app.canonical_digest(), pocketed_digest);
    assert!(app.redo());
    assert!(matches!(
        app.document.current().feature(FeatureId(4)).unwrap().kind(),
        FeatureKind::Pad(PadSpec { profile: PadProfile::Feature(_), extent: FeatureExtent::Blind(depth), operation: PadOperation::Cut { .. }, .. }) if depth.millimetres() == 12.0
    ));
}

#[test]
fn closed_polyline_path_preserves_points_and_rejects_invalid_input_atomically() {
    let mut app = KetchupApp::new();
    let points_mm = vec![
        [-12.5, 4.25],
        [80.0, 4.25],
        [95.5, 40.0],
        [35.0, 72.75],
        [-12.5, 40.0],
    ];
    assert!(app.create_closed_polyline(points_mm.clone()));
    let created = app.active_boxes()[1].clone();
    assert_eq!(created.extrusion_feature_id, None);
    assert_eq!(created.size_mm.z, 0.0);
    assert!(matches!(
        app.document
            .current()
            .feature(created.profile_feature_id)
            .unwrap()
            .kind().polygon_points(),
        Some(ref stored) if stored == &points_mm
    ));

    let digest = app.canonical_digest();
    let revision = app.document_revision();
    // A repeated corner leaves a zero-length side, so the loop is refused unchanged.
    assert!(!app.create_closed_polyline(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 0.0], [0.0, 10.0],]));
    assert_eq!(app.canonical_digest(), digest);
    assert_eq!(app.document_revision(), revision);
    // Drawing direction does not matter: a clockwise loop is as valid as the reverse.
    assert!(app.create_closed_polyline(vec![[0.0, 0.0], [0.0, 10.0], [10.0, 10.0], [10.0, 0.0],]));
}

#[test]
fn drawing_snap_acquires_box_corners_and_edge_midpoints_in_screen_space() {
    let mut app = KetchupApp::new();
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
    let face_center = app.project(Vec3::new(50.0, 30.0, 20.0), rect);

    let corner = Vec3::new(0.0, 0.0, 20.0);
    let corner_screen = app.project(corner, rect);
    let corner_pointer = corner_screen + (corner_screen - face_center).normalized() * 6.0;
    let corner_snap = app
        .scene_snap_at_screen(corner_pointer, rect, 8.0, None)
        .expect("a nearby pointer must acquire the corner");
    assert_eq!(corner_snap.kind, SnapKind::Endpoint);
    assert_eq!(corner_snap.position_mm, corner);
    assert_eq!(
        app.viewport_point_at_screen(corner_pointer, rect, corner.z),
        Some(corner)
    );

    let midpoint = Vec3::new(50.0, 0.0, 20.0);
    let midpoint_screen = app.project(midpoint, rect);
    let midpoint_pointer = midpoint_screen + (midpoint_screen - face_center).normalized() * 6.0;
    let midpoint_snap = app
        .scene_snap_at_screen(midpoint_pointer, rect, 8.0, None)
        .expect("a nearby pointer must acquire the edge midpoint");
    assert_eq!(midpoint_snap.kind, SnapKind::Midpoint);
    assert_eq!(midpoint_snap.position_mm, midpoint);

    let edge_point = Vec3::new(25.0, 0.0, 20.0);
    let edge_pointer = app.project(edge_point, rect);
    let edge_snap = app
        .scene_snap_at_screen(edge_pointer, rect, 8.0, None)
        .expect("a pointer anywhere along the edge must acquire the edge");
    assert_eq!(edge_snap.kind, SnapKind::Edge);
    assert_eq!(edge_snap.position_mm, edge_point);
    assert!(matches!(
        edge_snap.reference.element,
        ElementId::Snap { .. }
    ));

    app.face_workflow.set_snaps_enabled(false);
    assert_ne!(
        app.viewport_point_at_screen(corner_pointer, rect, corner.z),
        Some(corner),
        "turning snaps off must also disable snapping during drawing"
    );

    app.face_workflow.set_snaps_enabled(true);
    select_initial_top_face(&mut app);
    app.set_rotate_axis_lock(Some(Axis::Z));
    assert!(app.rotate_selected(30.0));
    let transform = app.document.current().scene_query()[0].transform;
    let rotated_corner = transform_model_point(transform, corner);
    let rotated_center = transform_model_point(transform, Vec3::new(50.0, 30.0, 20.0));
    let rotated_corner_screen = app.project(rotated_corner, rect);
    let rotated_center_screen = app.project(rotated_center, rect);
    let rotated_pointer =
        rotated_corner_screen + (rotated_corner_screen - rotated_center_screen).normalized() * 6.0;
    let rotated_snap = app
        .scene_snap_at_screen(rotated_pointer, rect, 8.0, None)
        .expect("a rotated canonical corner must remain snappable");
    assert_eq!(rotated_snap.kind, SnapKind::Endpoint);
    assert_eq!(rotated_snap.position_mm, rotated_corner);
}

#[test]
fn push_pull_keeps_the_opposite_face_fixed_on_screen() {
    let mut app = KetchupApp::new();
    select_initial_top_face(&mut app);
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
    let bottom = Vec3::new(0.0, 0.0, 0.0);
    let top = Vec3::new(0.0, 0.0, app.document_height_mm());
    let bottom_before = app.project(bottom, rect);
    let top_before = app.project(top, rect);

    app.set_push_pull_distance_input("20");
    assert!(app.start_preview());

    assert_eq!(app.project(bottom, rect), bottom_before);
    assert_ne!(app.project(Vec3::new(0.0, 0.0, 40.0), rect), top_before);
}

#[test]
fn confirmed_push_pull_can_be_undone_and_redone() {
    let mut app = KetchupApp::new();
    select_initial_top_face(&mut app);
    assert!(!app.can_undo());

    app.set_push_pull_distance_input("22");
    assert!(app.start_preview());
    assert!(app.confirm_preview());
    assert_eq!(app.document_height_mm(), 42.0);

    assert!(app.undo());
    assert_eq!(app.document_height_mm(), 20.0);
    assert!(app.can_redo());

    assert!(app.redo());
    assert_eq!(app.document_height_mm(), 42.0);
}

#[test]
fn typed_push_pull_values_correct_the_last_one_instead_of_stacking() {
    let mut app = KetchupApp::new();
    let base_height = app.document_height_mm();
    app.active_tool = ActiveTool::PushPull;
    app.selection.select_exact(
        SelectionId {
            definition_id: INITIAL_BOX_DEFINITION,
            instance_path: InstancePath::root(OccurrenceId(1)),
            element: ElementId::Face {
                axis: Axis::Z,
                side: Side::Maximum,
            },
        },
        false,
    );

    let base_digest = app.canonical_digest();
    app.value_box.input = "20".to_owned();
    assert!(app.apply_value_input());
    let original_revision = app.document_revision();
    assert_eq!(app.document_height_mm(), base_height + 20.0);
    assert_eq!(app.document.visible_undo_steps(), 1);

    app.value_box.input = "25".to_owned();
    assert!(app.apply_value_input());
    assert_eq!(app.document_revision(), original_revision + 1);
    assert_eq!(app.document_height_mm(), base_height + 25.0);
    assert_eq!(app.document.visible_undo_steps(), 1);

    app.value_box.input = "0".to_owned();
    assert!(app.apply_value_input());
    assert_eq!(app.document_revision(), original_revision + 2);
    assert_eq!(app.document_height_mm(), base_height);
    assert_eq!(app.document.visible_undo_steps(), 1);

    assert!(app.undo());
    assert_eq!(app.document_height_mm(), base_height);
    assert_eq!(app.canonical_digest(), base_digest);
    assert!(!app.can_undo(), "corrections must stay one undo step");
}

#[test]
fn rejected_push_pull_correction_preserves_the_last_valid_operation() {
    let mut app = KetchupApp::new();
    app.active_tool = ActiveTool::PushPull;
    app.selection.select_exact(
        SelectionId {
            definition_id: INITIAL_BOX_DEFINITION,
            instance_path: InstancePath::root(OccurrenceId(1)),
            element: ElementId::Face {
                axis: Axis::Z,
                side: Side::Maximum,
            },
        },
        false,
    );
    app.value_box.input = "20".to_owned();
    assert!(app.apply_value_input());
    let valid_height = app.document_height_mm();
    let valid_revision = app.document_revision();
    let valid_digest = app.canonical_digest();
    let valid_undo_steps = app.document.visible_undo_steps();

    app.value_box.input = "-100".to_owned();
    assert!(!app.apply_value_input());
    assert_eq!(app.document_height_mm(), valid_height);
    assert_eq!(app.document_revision(), valid_revision);
    assert_eq!(app.canonical_digest(), valid_digest);
    assert_eq!(app.document.visible_undo_steps(), valid_undo_steps);
    assert_eq!(
        app.push_pull
            .last
            .as_ref()
            .map(|operation| operation.canonical_digest.as_str()),
        Some(valid_digest.as_str())
    );
}

#[test]
fn shared_definition_push_pull_previews_each_occurrence_and_explains_impact() {
    let mut app = KetchupApp::new();
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(2),
                definition_id: DefinitionId(1),
                name: "Box-1 #2".to_owned(),
                transform: Transform::from_translation(250.0, 0.0, 0.0).unwrap(),
                parent: None,
                tags: Default::default(),
                visible: true,
            },
        ]))
        .unwrap();
    app.selection.select_exact(
        SelectionId {
            definition_id: INITIAL_BOX_DEFINITION,
            instance_path: InstancePath::root(OccurrenceId(1)),
            element: ElementId::Face {
                axis: Axis::Z,
                side: Side::Maximum,
            },
        },
        false,
    );
    app.push_pull.distance_input = "60".to_owned();

    assert!(app.start_preview());
    let rendered = app
        .active_boxes()
        .into_iter()
        .map(|item| app.render_box(item))
        .collect::<Vec<_>>();
    assert_eq!(rendered[0].origin_mm, Vec3::ZERO);
    assert_eq!(rendered[1].origin_mm, Vec3::new(250.0, 0.0, 0.0));
    assert_eq!(rendered[0].size_mm.z, 80.0);
    assert_eq!(rendered[1].size_mm.z, 80.0);
    assert!(app.digest.contains("2 occurrences follow"));

    app.cancel_preview();
    app.selection.select_exact(
        SelectionId {
            definition_id: INITIAL_BOX_DEFINITION,
            instance_path: InstancePath::root(OccurrenceId(1)),
            element: ElementId::Face {
                axis: Axis::X,
                side: Side::Minimum,
            },
        },
        false,
    );
    app.push_pull.distance_input = "30".to_owned();
    assert!(app.start_preview());
    let rendered = app
        .active_boxes()
        .into_iter()
        .map(|item| app.render_box(item))
        .collect::<Vec<_>>();
    assert_eq!(rendered[0].origin_mm.x, -30.0);
    assert_eq!(rendered[1].origin_mm.x, 250.0);
    assert_eq!(rendered[0].size_mm.x, 130.0);
    assert_eq!(rendered[1].size_mm.x, 130.0);
}

/// The sides of a typed rectangle, or `None` when the value was refused,
/// with the digest it left.
fn typed_rectangle(decimal: DecimalSeparator, input: &str) -> (Option<Vec3>, String) {
    let mut app = KetchupApp::new();
    app.window.decimal = decimal;
    app.dispatch_command(AppCommand::Rectangle);
    app.gesture.sketch.start = Some(Vec3::new(0.0, 0.0, 0.0));
    app.gesture.sketch.cursor = Some(Vec3::new(10.0, 10.0, 0.0));
    app.value_box.input = input.to_owned();
    let drawn = app
        .apply_value_input()
        .then(|| app.active_boxes()[1].size_mm);
    (drawn, app.digest.clone())
}

/// D-2 (review 2026-10-17, operator decision): a rectangle's sides are
/// separated by `;`, `x` or `:` on any system, a comma is decimal where the
/// system's separator is one, and refused with the hint `80;60` elsewhere.
#[test]
fn a_rectangle_reads_its_sides_with_the_one_rule_of_the_window() {
    use DecimalSeparator::{Comma, Point};
    for decimal in [Comma, Point] {
        for input in ["80;60", "80x60", "80:60", "8cm x 600mm/10"] {
            let (drawn, digest) = typed_rectangle(decimal, input);
            assert_eq!(
                drawn,
                Some(Vec3::new(80.0, 60.0, 0.0)),
                "{input} {decimal:?} {digest}"
            );
        }
        assert_eq!(typed_rectangle(decimal, "80*60").0, None, "{decimal:?}");
    }
    let (drawn, _) = typed_rectangle(Comma, "2*20,30;12,5");
    assert!((drawn.unwrap() - Vec3::new(40.6, 12.5, 0.0)).length() < 1e-9);
    assert_eq!(
        typed_rectangle(Comma, "80,60").0,
        None,
        "80,60 is 80.6 mm there"
    );
    let (drawn, digest) = typed_rectangle(Point, "80,60");
    assert_eq!(drawn, None);
    assert!(digest.contains("80;60"), "{digest}");
}

/// R1223og-DR-10: the hint said to type `3000,2000`, which the box refuses or reads as one
/// number. What it shows draws the rectangle in every language and decimal setting.
#[test]
fn the_size_the_rectangle_hint_shows_draws_that_rectangle() {
    use DecimalSeparator::{Comma, Point};
    for catalog in [
        LocaleCatalog::english(),
        LocaleCatalog::slovak(),
        LocaleCatalog::german(),
        LocaleCatalog::hungarian(),
        LocaleCatalog::romanian(),
    ] {
        let hint = catalog.text("hint-rectangle");
        let shown = hint
            .split(['“', '”', '„'])
            .find(|part| part.starts_with(|c: char| c.is_ascii_digit()))
            .unwrap_or_else(|| panic!("no size in {hint}"));
        for decimal in [Comma, Point] {
            let (drawn, digest) = typed_rectangle(decimal, shown);
            assert_eq!(
                drawn,
                Some(Vec3::new(3000.0, 2000.0, 0.0)),
                "{hint} {decimal:?} {digest}"
            );
        }
        let label = catalog.text("value-label-width-depth");
        assert!(label.contains(';') && !label.contains(','), "{label}");
    }
}

#[test]
fn exact_rectangle_and_push_pull_are_atomic_undo_steps() {
    let mut app = KetchupApp::new();
    app.dispatch_command(AppCommand::Rectangle);
    app.gesture.sketch.start = Some(Vec3::new(40.0, 30.0, 20.0));
    app.gesture.sketch.cursor = Some(Vec3::new(20.0, 10.0, 20.0));
    app.value_box.input = "300;200".to_owned();

    assert!(app.apply_value_input());
    assert_eq!(app.active_box_count(), 2);
    let created = app.active_boxes()[1].clone();
    assert_eq!(created.origin_mm, Vec3::new(-260.0, -170.0, 20.0));
    assert_eq!(created.size_mm, Vec3::new(300.0, 200.0, 0.0));
    assert_eq!(app.document.visible_undo_steps(), 1);

    app.dispatch_command(AppCommand::PushPull);
    app.value_box.input = "55".to_owned();
    assert!(app.apply_value_input());
    assert_eq!(app.active_boxes()[1].size_mm.z, 55.0);
    assert_eq!(app.document.visible_undo_steps(), 2);

    assert!(app.undo());
    assert_eq!(app.active_boxes()[1].size_mm.z, 0.0);
    assert!(app.undo());
    assert_eq!(app.active_box_count(), 1);
    assert!(app.redo());
    assert!(app.redo());
    assert_eq!(app.active_boxes()[1].size_mm.z, 55.0);
}

/// Review R1223og-MV-13: the way a part gives when its minimum side is pulled is measured
/// in the model, also in a turned group; the opposite side stays where it was.
#[test]
fn a_minimum_side_of_a_part_in_a_turned_group_moves_and_the_opposite_one_stays() {
    for axis in [Axis::X, Axis::Y] {
        let mut app = KetchupApp::new();
        let turned = OccurrenceId(2);
        app.document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::CreateGroup {
                    id: GroupId(1),
                    name: "Turned".to_owned(),
                    transform: world_axis_rotation_transform(
                        Vec3::new(0.0, 0.0, 0.0),
                        Vec3::new(0.0, 0.0, 1.0),
                        90.0,
                    )
                    .unwrap(),
                    parent: None,
                },
                CanonicalCommand::CreateOccurrence {
                    id: turned,
                    definition_id: INITIAL_BOX_DEFINITION,
                    name: "Board".to_owned(),
                    transform: Transform::from_translation(200.0, 0.0, 0.0).unwrap(),
                    parent: Some(GroupId(1)),
                    tags: Default::default(),
                    visible: true,
                },
            ]))
            .unwrap();
        let bounds = |app: &KetchupApp| {
            let boxes = app.active_boxes();
            let item = boxes
                .iter()
                .find(|item| item.instance_path == InstancePath::root(turned))
                .unwrap();
            [item.origin_mm, item.origin_mm + item.size_mm]
        };
        let [low, high] = bounds(&app);
        app.selection.primary = Some(SelectionId {
            definition_id: INITIAL_BOX_DEFINITION,
            instance_path: InstancePath::root(turned),
            element: ElementId::Face {
                axis,
                side: Side::Minimum,
            },
        });
        app.set_push_pull_distance_input("30");
        assert!(app.start_preview() && app.confirm_preview(), "{axis:?}");
        let [new_low, new_high] = bounds(&app);
        assert!(length(new_high - high) < 1e-9, "{axis:?}: {new_high:?}");
        let pulled = low - axis_vector(axis, 30.0);
        assert!(length(new_low - pulled) < 1e-9, "{axis:?}: {new_low:?}");
    }
}
