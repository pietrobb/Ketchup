//! What a command that cannot run says: doing it makes the command run.
use crate::*;

fn said(app: &KetchupApp, key: &str) -> Vec<AppCommand> {
    let text = app.catalog.text(key);
    CommandRegistry::COMMANDS
        .iter()
        .map(|spec| spec.id)
        .filter(|id| !app.command_enabled(*id) && app.command_unavailable_reason(*id) == text)
        .collect()
}

/// Does what every command that says `key` asks for; each then runs or says something else
/// that is still missing. Gives what they said.
fn follow(app: &mut KetchupApp, key: &str, step: impl FnOnce(&mut KetchupApp)) -> Vec<AppCommand> {
    let asked = said(app, key);
    assert!(!asked.is_empty(), "{key} is said by no command");
    step(app);
    let still = said(app, key);
    assert!(still.is_empty(), "{key} does not help {still:?}");
    asked
}

fn path(id: u64) -> InstancePath {
    InstancePath::root(OccurrenceId(id))
}

#[test]
fn every_command_that_cannot_run_says_what_it_needs() {
    let mut app = KetchupApp::new();
    for part_selected in [false, true] {
        app.clear_selection();
        if part_selected {
            app.select_from_outliner(path(1), false);
        }
        for spec in CommandRegistry::COMMANDS {
            if !app.command_enabled(spec.id) {
                let why = app.command_unavailable_reason(spec.id);
                assert!(
                    !why.is_empty() && !why.contains("command-"),
                    "{:?}",
                    spec.id
                );
            }
        }
    }
    // With a part selected no command asks for one.
    assert_eq!(said(&app, "command-unavailable-pick-object"), []);
}

#[test]
fn doing_what_a_command_asks_for_makes_it_run() {
    let mut app = KetchupApp::new();
    app.clear_selection();
    follow(&mut app, "command-unavailable-pick-one-part", |app| {
        app.select_from_outliner(path(1), false);
    });
    assert!(app.command_enabled(AppCommand::GroundOccurrence));
    let copied = follow(&mut app, "command-unavailable-no-other-copy", |app| {
        assert!(app.copy_selected(Vec3::new(500.0, 0.0, 0.0)));
        app.select_from_outliner(path(1), false);
    });
    assert_eq!(
        copied,
        [AppCommand::MakeUnique, AppCommand::SelectAllInstances]
    );
    assert!(copied.iter().all(|id| app.command_enabled(*id)));

    follow(&mut app, "command-unavailable-no-layer", |app| {
        let tag = CanonicalCommand::CreateTag {
            id: TagId(1),
            name: "Doors".to_owned(),
            visible: true,
        };
        app.document
            .apply_batch(&CommandBatch::new(vec![tag]))
            .unwrap();
    });
    assert!(app.command_enabled(AppCommand::AssignTag));

    follow(&mut app, "command-unavailable-not-grounded", |app| {
        app.dispatch_command(AppCommand::GroundOccurrence);
    });
    assert!(app.command_enabled(AppCommand::UngroundOccurrence));

    app.clear_selection();
    follow(&mut app, "command-unavailable-pick-two-objects", |app| {
        app.select_from_outliner(path(1), false);
        app.select_from_outliner(path(2), true);
    });
    assert!(app.command_enabled(AppCommand::Group));

    follow(&mut app, "command-unavailable-pick-hidden", |app| {
        app.dispatch_command(AppCommand::Hide);
        app.select_from_outliner(path(1), false);
    });
    assert!(app.command_enabled(AppCommand::Unhide));
    assert_eq!(
        said(&app, "command-unavailable-already-hidden"),
        [AppCommand::Hide]
    );
}

#[test]
fn a_command_of_a_drawing_asks_for_one() {
    let mut app = KetchupApp::new();
    let asked = follow(&mut app, "command-unavailable-no-drawing", |app| {
        app.dispatch_command(AppCommand::DrawIntoUnderlay);
        app.cancel_or_deselect(false);
    });
    for id in [
        AppCommand::HatchIntoUnderlay,
        AppCommand::PrintWindowToPdf,
        AppCommand::MatchProperties,
    ] {
        assert!(asked.contains(&id) && app.command_enabled(id), "{id:?}");
    }
}
