//! What a frame costs with a group selected, counted in calls and not in time, and the box
//! of the hovered group.
use super::object_pick::SELECTED_PARTS_READ;
use super::patterns::SOURCES_COMPARED;
use crate::transform_operation::PLANS_PREPARED;
use crate::*;
use egui_kittest::Harness;
use std::{cell::Cell, thread::LocalKey};

const GROUP: GroupId = GroupId(1);

/// A window with a group of `count` boards, 100 mm apart from `x` on, selected.
fn group_of(count: u64, x: f64) -> KetchupApp {
    let mut app = KetchupApp::new();
    let mut commands = vec![CanonicalCommand::CreateGroup {
        id: GROUP,
        name: "Boards".to_owned(),
        transform: Transform::from_translation(x, 0.0, 0.0).unwrap(),
        parent: None,
    }];
    commands.extend(
        (10..10 + count).map(|id| CanonicalCommand::CreateOccurrence {
            id: OccurrenceId(id),
            definition_id: INITIAL_BOX_DEFINITION,
            name: format!("Board {id}"),
            transform: Transform::from_translation((id - 10) as f64 * 100.0, 0.0, 0.0).unwrap(),
            parent: Some(GROUP),
            tags: BTreeSet::new(),
            visible: true,
        }),
    );
    app.document
        .apply_batch(&CommandBatch::new(commands))
        .unwrap();
    assert!(app.select_group(GROUP));
    app
}

/// How much `counter` grows in one frame of `app`, once it is settled.
fn per_frame(app: KetchupApp, counter: &'static LocalKey<Cell<usize>>) -> usize {
    let mut harness = Harness::builder()
        .with_size(Vec2::new(1600.0, 1000.0))
        .with_step_dt(1.0 / 60.0)
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.step();
    harness.step();
    counter.set(0);
    harness.step();
    counter.get()
}

#[test]
fn a_frame_of_a_moved_group_plans_as_often_for_many_parts_as_for_two() {
    let cost = |count| {
        let mut app = group_of(count, 0.0);
        app.active_tool = ActiveTool::Move;
        let part = SelectionId {
            definition_id: INITIAL_BOX_DEFINITION,
            instance_path: InstancePath::root(OccurrenceId(10)),
            element: ElementId::Face {
                axis: Axis::Z,
                side: Side::Maximum,
            },
        };
        app.hover.target = Some(part);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
        let pointer = app.project(Vec3::new(50.0, 30.0, 20.0), rect);
        assert!(app.begin_move_drag_at(pointer, rect, false));
        let mut drag = app
            .take_move_session(Some(ToolSessionPhase::Gesture))
            .unwrap();
        drag.delta_mm = Vec3::new(20.0, 10.0, 0.0);
        app.set_move_session(ToolSessionPhase::Gesture, drag);
        assert_eq!(app.previewed_paths().len(), usize::try_from(count).unwrap());
        per_frame(app, &PLANS_PREPARED)
    };
    let few = cost(2);
    assert!(few > 0, "the move is shown");
    assert_eq!(cost(40), few);
}

#[test]
fn a_frame_of_a_pattern_preview_compares_the_selection_as_often_for_many_parts_as_for_two() {
    let cost = |count| {
        let mut app = group_of(count, 0.0);
        app.begin_linear_pattern();
        assert!(app.preview_pending_pattern());
        assert!(app.has_occurrence_operation_preview());
        per_frame(app, &SOURCES_COMPARED)
    };
    let few = cost(2);
    assert!(few > 0, "the pattern is shown");
    assert_eq!(cost(40), few);
}

#[test]
fn the_parts_of_the_selection_are_read_once_until_something_changes() {
    assert_eq!(per_frame(group_of(40, 0.0), &SELECTED_PARTS_READ), 0);

    let mut app = group_of(3, 0.0);
    let hidden = CanonicalCommand::SetOccurrenceVisibility {
        id: OccurrenceId(12),
        visible: false,
    };
    assert_eq!(app.hidden_selected_count(), 0);
    app.document
        .apply_batch(&CommandBatch::new(vec![hidden]))
        .unwrap();
    assert_eq!(app.hidden_selected_count(), 1);
    app.selection.clear();
    assert_eq!(app.hidden_selected_count(), 0);
}

/// Two files with the same group at another place, at the same revision.
#[test]
fn the_box_of_a_hovered_group_is_that_of_the_open_document() {
    let folder = tempfile::tempdir().unwrap();
    let saved = |x: f64| {
        let path = folder.path().join(format!("{x}.ketchup"));
        let app = group_of(2, x);
        ketchup_model::persistence::save_atomic(&path, &app.document.current()).unwrap();
        path
    };
    let paths = [saved(0.0), saved(1000.0)];
    let mut app = KetchupApp::new();
    let group = PickedObject::Group(GROUP);
    let boxes = paths.map(|path| {
        assert!(app.open_document_path(&path));
        let [minimum, _] = app.hovered_object_bounds(&group).unwrap();
        (app.document.current().revision_id(), minimum.x)
    });
    assert_eq!(boxes[0].0, boxes[1].0, "the same revision");
    assert_eq!([boxes[0].1, boxes[1].1], [0.0, 1000.0]);
}
