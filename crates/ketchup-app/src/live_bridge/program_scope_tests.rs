use super::*;
use ketchup_model::document::{CanonicalCommand, DefinitionId, Transform};

const CABINET: GroupId = GroupId(20);
const DRAWER: GroupId = GroupId(21);
const MARKS: GroupId = GroupId(22);
const HANDLES: GroupId = GroupId(23);

/// The first part, a cabinet with a drawer and logical marks, both groups in
/// it, and handles in the marks; a part of the drawer is hidden.
fn app() -> KetchupApp {
    let mut app = KetchupApp::new();
    app.selection.clear();
    let group = |id, name: &str, parent| CanonicalCommand::CreateGroup {
        id,
        name: name.into(),
        transform: Transform::identity(),
        parent,
    };
    let part = |id, parent, visible| CanonicalCommand::CreateOccurrence {
        id: OccurrenceId(id),
        definition_id: DefinitionId(1),
        name: format!("part {id}"),
        transform: Transform::from_translation(0.0, 0.0, f64::from(id_offset(id))).unwrap(),
        parent: Some(parent),
        tags: Default::default(),
        visible,
    };
    app.document
        .apply_batch(&CommandBatch::new(vec![
            group(CABINET, "Cabinet", None),
            group(DRAWER, "Drawer", Some(CABINET)),
            group(MARKS, "Marks", Some(CABINET)),
            CanonicalCommand::SetGroupLogical {
                id: MARKS,
                logical: true,
            },
            group(HANDLES, "Handles", Some(MARKS)),
            part(2, CABINET, true),
            part(3, DRAWER, false),
            part(4, HANDLES, true),
        ]))
        .unwrap();
    app
}

/// Far enough apart that no two parts collide.
fn id_offset(id: u64) -> u16 {
    u16::try_from(id).unwrap() * 5_000
}

fn copy(selector: AssistantCadEntitySelector) -> AssistantCadEditProgram {
    AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::Copy {
            selector,
            translation_mm: [9_000.0, 0.0, 0.0],
        }],
    }
}

fn roots(parts: &[u64], groups: &[GroupId]) -> AssistantCadEditProgram {
    copy(AssistantCadEntitySelector::Roots {
        occurrence_ids: parts.to_vec(),
        group_ids: groups.iter().map(|id| id.0).collect(),
    })
}

#[test]
fn a_group_is_named_from_the_context_it_lies_in() {
    let mut app = app();
    let window = busy::Requester::Window;
    let client = busy::Requester::Client { ui_busy: false };
    let outside = Err("unsupported_selection_scope");
    // (the open group, the group named, the answer); a hidden member is no
    // reason to refuse, and a logical group is no boundary.
    let cases = [
        (None, CABINET, Ok(())),
        (None, DRAWER, outside),
        (None, MARKS, outside),
        (None, GroupId(99), Err("entity_not_found")),
        (Some(CABINET), DRAWER, Ok(())),
        (Some(CABINET), HANDLES, Ok(())),
        (Some(CABINET), CABINET, outside),
        (Some(DRAWER), HANDLES, outside),
    ];
    for (open, group, expected) in cases {
        app.selection.edit_context = open.map(EditContext::Group).into_iter().collect();
        for requester in [window, client] {
            assert_eq!(
                LiveBridge::scoped_program(&app, roots(&[], &[group]), requester).map(drop),
                expected,
                "{group:?} with {open:?} open"
            );
        }
    }
    // The parts beside the groups keep their own rules.
    app.selection.edit_context.clear();
    let scope = |program, requester| LiveBridge::scoped_program(&app, program, requester).map(drop);
    assert_eq!(scope(roots(&[1], &[CABINET]), client), Ok(()));
    assert_eq!(scope(roots(&[2], &[CABINET]), client), outside);
    assert_eq!(
        scope(roots(&[3], &[CABINET]), window),
        Err("selection_hidden")
    );
}

#[test]
fn a_client_copies_a_whole_group_in_one_undo_step() {
    let mut app = app();
    let mut bridge = transport::start(egui::Context::default()).unwrap();
    let steps = app.undo_step_count();
    let stamp = app.live_bridge_stamp();
    let proposed = bridge
        .execute(
            &mut app,
            Request::Propose {
                expected: Some(stamp.clone()),
                selection: Some(Vec::new()),
                program: roots(&[], &[CABINET]),
            },
            false,
        )
        .unwrap();
    bridge
        .execute(
            &mut app,
            Request::Commit {
                expected: Some(stamp),
                proposal_id: proposed["proposal_id"].as_u64().unwrap(),
            },
            false,
        )
        .unwrap();
    let after = app.document.current();
    assert_eq!(after.occurrences().count(), 7);
    let copy = after.groups().find(|group| group.name() == "Cabinet 2");
    let inside = (after.groups())
        .filter(|group| group.parent() == Some(copy.unwrap().id()))
        .count();
    assert_eq!(inside, 2);
    assert_eq!(
        after.occurrences().filter(|part| !part.visible()).count(),
        2
    );
    assert_eq!(app.undo_step_count(), steps + 1);
    assert!(app.undo());
    assert_eq!(app.document.current().occurrences().count(), 4);
}

/// "The current selection" copied part by part into the group it lay in, and
/// without the hidden parts.
#[test]
fn a_copy_of_the_current_selection_takes_a_selected_group_whole() {
    let selection = || AssistantCadEntitySelector::CurrentSelection {};
    let mirror = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::Mirror {
            selector: selection(),
            plane_origin_mm: [-5_000.0, 0.0, 0.0],
            plane_normal: [1.0, 0.0, 0.0],
        }],
    };
    for program in [copy(selection()), mirror] {
        let mut app = app();
        app.select_group(CABINET);
        assert_eq!(app.selected_groups(), [CABINET].into());
        commit(&mut app, program);
        let after = app.document.current();
        assert_eq!(after.occurrences().count(), 7);
        assert_eq!(after.groups().count(), 8);
        let copy = after.groups().find(|group| group.name() == "Cabinet 2");
        let inside = copy.map(|group| [group.id()].into()).unwrap_or_default();
        let hidden = crate::app::object_pick::group_parts(&after, &inside);
        assert_eq!(hidden.filter(|part| !part.visible()).count(), 1);
    }
}

/// The hidden part of a selected group moves with it.
#[test]
fn a_client_moves_the_selected_group_whole() {
    let mut app = app();
    app.select_group(CABINET);
    let before = app.document.current();
    let program = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::Transform {
            selector: AssistantCadEntitySelector::CurrentSelection {},
            translation_mm: [9_000.0, 0.0, 0.0],
            rotation: None,
        }],
    };
    commit(&mut app, program);
    let after = app.document.current();
    for id in [2, 3, 4].map(OccurrenceId) {
        let x = |snapshot: &Snapshot| {
            let world = snapshot.world_transform_for_occurrence(id).unwrap();
            world.matrix()[3]
        };
        assert_eq!(x(&after), x(&before) + 9_000.0, "{id:?}");
    }
}

/// Delete of the window refuses to take what nobody sees, and so does that of a client that
/// names only "the current selection". One that names the group takes it whole.
#[test]
fn a_client_does_not_delete_hidden_parts_with_the_selection() {
    let mut app = app();
    let client = busy::Requester::Client { ui_busy: false };
    let delete = |selector| AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::Delete {
            selector,
            dependency_policy:
                ketchup_assistant::sidecar::AssistantCadDeletePolicy::RemoveReferences,
        }],
    };
    let selection = || delete(AssistantCadEntitySelector::CurrentSelection {});
    app.select_group(CABINET);
    let scoped = LiveBridge::scoped_program(&app, selection(), client);
    assert_eq!(scoped.map(drop), Err("selection_hidden"));
    let named = delete(AssistantCadEntitySelector::Roots {
        occurrence_ids: Vec::new(),
        group_ids: vec![CABINET.0],
    });
    let scoped = LiveBridge::scoped_program(&app, named, client);
    assert_eq!(scoped.map(drop), Ok(()));

    let show = CanonicalCommand::SetOccurrenceVisibility {
        id: OccurrenceId(3),
        visible: true,
    };
    let shown = CommandBatch::new(vec![show]);
    app.document.apply_batch(&shown).unwrap();
    commit(&mut app, selection());
    let after = app.document.current();
    assert_eq!(
        (after.occurrences().count(), after.groups().count()),
        (1, 0)
    );
}

/// Proposes and commits `program` as a client that names no selection.
fn commit(app: &mut KetchupApp, program: AssistantCadEditProgram) {
    let mut bridge = transport::start(egui::Context::default()).unwrap();
    let stamp = app.live_bridge_stamp();
    let propose = Request::Propose {
        expected: Some(stamp.clone()),
        selection: None,
        program,
    };
    let proposed = bridge.execute(app, propose, false).unwrap();
    let commit = Request::Commit {
        expected: Some(stamp),
        proposal_id: proposed["proposal_id"].as_u64().unwrap(),
    };
    bridge.execute(app, commit, false).unwrap();
}

/// What the copy commands take is kept between frames, never past an edit or
/// another selection.
#[test]
fn what_would_be_copied_follows_the_document_and_the_selection() {
    let mut app = app();
    app.select_group(CABINET);
    let parts = |app: &KetchupApp| app.selected_copy_source().unwrap().part_count();
    assert_eq!((parts(&app), parts(&app)), (3, 3));
    app.document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceParent {
                id: OccurrenceId(1),
                parent: Some(DRAWER),
            },
        ]))
        .unwrap();
    assert_eq!(parts(&app), 4);
    app.document.undo().unwrap();
    assert_eq!(parts(&app), 3);
    app.selection.edit_context = vec![EditContext::Group(CABINET)];
    app.select_group(HANDLES);
    assert_eq!(parts(&app), 1);
}
