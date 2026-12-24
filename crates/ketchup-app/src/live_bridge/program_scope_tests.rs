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
                LiveBridge::program_scope(&app, &roots(&[], &[group]), requester),
                expected,
                "{group:?} with {open:?} open"
            );
        }
    }
    // The parts beside the groups keep their own rules.
    app.selection.edit_context.clear();
    let scope = |program, requester| LiveBridge::program_scope(&app, &program, requester);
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
