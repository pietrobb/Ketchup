//! Lines and arcs are edges; edges that close make a face (R1223og-DR-G3, R1223og-DR-G4).

use crate::group_shapes_ui::{drawn_outlines, grouped, moved, open_groups, placed};
use crate::harness::{Shell, ctrl};
use crate::solids_by_hand::{
    Bounds, assert_close, click, program_document_of, program_owns_the_document, solids, typed, v,
};
use crate::typed_values_ui::lines;
use eframe::egui::Key;
use ketchup_app::AppCommand;
use ketchup_app::dialogs::ScriptedFileDialogs;
use ketchup_model::document::{
    CanonicalCommand, CollectionId, CommandBatch, DefinitionId, DocumentStore, FeatureId,
    FeatureKind, GroupId, OccurrenceId, ProfileSegment,
};
use ketchup_model::persistence;

fn from_above(mut shell: Shell) -> Shell {
    for command in [AppCommand::ViewTop, AppCommand::ZoomFit] {
        shell.click_menu_command("menu-view", command);
        shell.close_menu("menu-view");
    }
    shell
}

/// The default 100 x 60 x 20 box, drawn on from above.
fn above_the_box() -> Shell {
    from_above(Shell::new())
}

/// Clicks `points` of the top of the box with `tool`, chosen anew.
fn draw(shell: &mut Shell, tool: Key, points: &[[f64; 2]]) {
    shell.press_key(tool);
    for [x, y] in points {
        click(shell, v(*x, *y, 20.0));
    }
}

/// Draws lines through `points` and leaves the chain.
fn chain(shell: &mut Shell, points: &[[f64; 2]]) {
    draw(shell, Key::L, points);
    shell.press_key(Key::Escape);
}

/// Area, bounds and part of every outline with a face.
fn faces(shell: &Shell) -> Vec<(f64, Bounds, OccurrenceId)> {
    let snapshot = shell.app().document_snapshot();
    let closed = |id: &OccurrenceId| {
        let part = snapshot.occurrence(*id).unwrap();
        snapshot.features().any(|feature| {
            feature.definition_id() == part.definition_id()
                && matches!(feature.kind(), FeatureKind::Profile { closed: true, .. })
        })
    };
    let outlines = drawn_outlines(shell).into_iter();
    outlines.filter(|(_, _, id)| closed(id)).collect()
}

/// The one face drawn has `area`, and `loose` lines are left.
#[track_caller]
fn assert_face(shell: &Shell, area: f64, loose: usize, what: &str) -> OccurrenceId {
    let said = shell.app().action_digest();
    let [(actual, _, id)] = faces(shell)[..] else {
        panic!("{what}: one face, not {}: {said}", faces(shell).len())
    };
    assert_close(actual, area, 1e-3, &format!("{what}: {said}"));
    assert_eq!(lines(shell).len(), loose, "{what}: loose lines: {said}");
    id
}

#[track_caller]
fn assert_no_face(shell: &Shell, loose: usize, what: &str) {
    let said = shell.app().action_digest();
    assert_eq!(faces(shell), [], "{what}: {said}");
    assert_eq!(lines(shell).len(), loose, "{what}: loose lines: {said}");
}

#[test]
fn the_last_side_closes_lines_drawn_before_also_in_a_file_opened_again() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("lines.ketchup");
    let dialogs = ScriptedFileDialogs::new()
        .queue_save(&path)
        .queue_open(&path)
        .always_discard();
    let mut shell = from_above(Shell::with_dialogs(dialogs));
    chain(
        &mut shell,
        &[[20.0, 10.0], [70.0, 10.0], [70.0, 40.0], [20.0, 40.0]],
    );
    let open = shell.app().canonical_digest();
    shell.click_menu_command("menu-file", AppCommand::SaveAs);
    shell.click_menu_command("menu-file", AppCommand::New);
    shell.click_menu_command("menu-file", AppCommand::Open);
    let mut shell = from_above(shell);
    let undo = shell.app().undo_step_count();
    draw(&mut shell, Key::L, &[[20.0, 40.0], [20.0, 10.0]]);
    assert_face(&shell, 1500.0, 0, "the fourth side");
    assert!(shell.app().selected_reference().is_some(), "selected");
    assert_eq!(shell.app().undo_step_count(), undo + 1);
    let said = shell.app().action_digest().to_owned();
    assert!(said.contains("4 edges"), "{said}");
    let closed = shell.app().canonical_digest();
    shell.key(Key::Z, ctrl());
    assert_eq!(shell.app().canonical_digest(), open, "the three lines");
    assert_no_face(&shell, 3, "undone");
    shell.key(Key::Y, ctrl());
    assert_eq!(shell.app().canonical_digest(), closed);
    // The chain ended with the face: the next click begins a line.
    click(&mut shell, v(80.0, 50.0, 20.0));
    assert_eq!(shell.app().canonical_digest(), closed);
}

/// Two chains apart, their lines drawn toward one another, and one side drawn twice.
#[test]
fn lines_drawn_in_any_order_and_direction_close_with_one_drawn_over_an_old_one() {
    let mut shell = above_the_box();
    chain(&mut shell, &[[20.0, 10.0], [70.0, 10.0]]);
    chain(&mut shell, &[[20.0, 40.0], [70.0, 40.0]]);
    chain(&mut shell, &[[70.0, 40.0], [70.0, 10.0]]);
    chain(&mut shell, &[[20.0, 10.0], [70.0, 10.0]]);
    assert_no_face(
        &shell,
        3,
        "the same line again takes the place of the old one",
    );
    chain(&mut shell, &[[20.0, 10.0], [20.0, 40.0]]);
    assert_face(&shell, 1500.0, 0, "joined by the last");
}

/// A chain that comes back to one of its own corners, or to another loose line.
#[test]
fn a_chain_closes_where_it_meets_itself_and_leaves_the_lines_outside_the_face() {
    let mut shell = above_the_box();
    let points = [
        [10.0, 10.0],
        [30.0, 10.0],
        [70.0, 10.0],
        [70.0, 40.0],
        [30.0, 40.0],
        [30.0, 10.0],
    ];
    draw(&mut shell, Key::L, &points);
    assert_face(&shell, 1200.0, 1, "the tail stays");
}

#[test]
fn a_crossing_chain_keeps_its_points_and_a_loop_that_makes_no_face_is_drawn_and_named() {
    let mut shell = above_the_box();
    draw(
        &mut shell,
        Key::L,
        &[[20.0, 10.0], [70.0, 40.0], [70.0, 10.0], [20.0, 40.0]],
    );
    let before = shell.app().canonical_digest();
    click(&mut shell, v(20.0, 10.0, 20.0));
    assert_eq!(shell.app().canonical_digest(), before, "nothing drawn");
    let said = shell.catalog().text("digest-shape-crosses");
    assert_eq!(shell.app().action_digest(), said);
    click(&mut shell, v(10.0, 25.0, 20.0));
    assert_no_face(&shell, 4, "the chain went on");
    shell.press_key(Key::Escape);

    // The same crossing closed by a line of its own.
    draw(&mut shell, Key::L, &[[10.0, 25.0], [20.0, 10.0]]);
    assert_no_face(&shell, 5, "drawn");
    let edge = shell.app().action_digest().to_owned();
    let why = shell.catalog().text("digest-edge-loop-crosses");
    let why = why.rsplit('—').next().unwrap().trim();
    assert!(edge.contains(why), "{edge} says {why}");
}

#[test]
fn a_loop_out_of_one_plane_is_drawn_and_named() {
    let mut shell = Shell::new();
    let corners = [
        v(100.0, 0.0, 20.0),
        v(100.0, 60.0, 20.0),
        v(0.0, 60.0, 20.0),
        v(0.0, 0.0, 0.0),
    ];
    shell.press_key(Key::L);
    for corner in corners {
        click(&mut shell, corner);
    }
    shell.press_key(Key::Escape);
    assert_no_face(&shell, 3, "three edges");
    shell.press_key(Key::L);
    click(&mut shell, corners[3]);
    click(&mut shell, corners[0]);
    assert_no_face(&shell, 4, "the fourth");
    let said = shell.app().action_digest();
    let why = shell.catalog().text("digest-edge-loop-not-flat");
    let why = why.rsplit('—').next().unwrap().trim();
    assert!(said.contains(why), "{said} says {why}");
}

#[test]
fn only_the_lines_of_the_opened_group_close_and_the_face_is_in_it() {
    let turn = crate::turned_group_ui::turn(90.0);
    let (_directory, mut shell, world) = grouped(turn, moved(0.0, 15.0, 5.0));
    let on_top = |x: f64, y: f64| placed(world, x, y, 20.0);
    let corners = [
        on_top(20.0, 15.0),
        on_top(60.0, 15.0),
        on_top(60.0, 35.0),
        on_top(20.0, 35.0),
    ];
    let side = |shell: &mut Shell, points: &[usize]| {
        shell.press_key(Key::L);
        for index in points {
            click(shell, corners[*index]);
        }
        shell.press_key(Key::Escape);
    };
    // A side at the top level, outside the group.
    side(&mut shell, &[3, 0]);
    shell.press_key(Key::Space);
    open_groups(&mut shell, placed(world, 70.0, 45.0, 20.0), 2);
    side(&mut shell, &[0, 1, 2, 3]);
    assert_no_face(&shell, 4, "the side outside is not of the group");
    side(&mut shell, &[3, 0]);
    let id = assert_face(&shell, 800.0, 1, "in the group");
    let snapshot = shell.app().document_snapshot();
    assert_eq!(snapshot.occurrence(id).unwrap().parent(), Some(GroupId(2)));
}

/// A document with the lines `placed`, each along `points` moved by its shift, and `more`.
fn stored(lines: &[([[f64; 2]; 2], &[[f64; 2]])], more: Vec<CanonicalCommand>) -> Shell {
    let mut commands = Vec::new();
    let mut occurrence = 0;
    for (id, ([start_mm, end_mm], shifts)) in (1..).zip(lines) {
        let definition_id = DefinitionId(id);
        commands.push(CanonicalCommand::CreateDefinition {
            id: definition_id,
            name: format!("Line {id}"),
        });
        commands.push(CanonicalCommand::CreateFeature {
            id: FeatureId(id),
            definition_id,
            name: format!("Edge {id}"),
            kind: FeatureKind::Profile {
                segments: vec![ProfileSegment::Line {
                    start_mm: *start_mm,
                    end_mm: *end_mm,
                }],
                closed: false,
            },
        });
        for [x, y] in *shifts {
            occurrence += 1;
            commands.push(CanonicalCommand::CreateOccurrence {
                id: OccurrenceId(occurrence),
                definition_id,
                name: format!("Line {id} at {occurrence}"),
                transform: moved(*x, *y, 0.0),
                parent: None,
                tags: Default::default(),
                visible: true,
            });
        }
    }
    commands.extend(more);
    let mut store = DocumentStore::default();
    store.apply_batch(&CommandBatch::new(commands)).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("lines.ketchup");
    persistence::save_atomic(&path, &store.current()).unwrap();
    std::mem::forget(directory);
    let mut shell = Shell::new();
    assert!(shell.app_mut().open_document_path(&path));
    from_above(shell)
}

/// A copy shares its definition with the line used up, and stays; a line a collection holds
/// stays too.
#[test]
fn a_copy_of_a_line_used_in_a_face_stays_and_a_line_in_a_collection_is_not_used() {
    const HERE: [[f64; 2]; 1] = [[0.0, 0.0]];
    let sides: [([[f64; 2]; 2], &[[f64; 2]]); 3] = [
        ([[0.0, 0.0], [50.0, 0.0]], &[[0.0, 0.0], [0.0, 45.0]]),
        ([[50.0, 0.0], [50.0, 30.0]], &HERE),
        ([[50.0, 30.0], [0.0, 30.0]], &HERE),
    ];
    let close = |shell: &mut Shell| {
        shell.press_key(Key::L);
        click(shell, v(0.0, 30.0, 0.0));
        click(shell, v(0.0, 0.0, 0.0));
    };
    let mut shell = stored(&sides, Vec::new());
    close(&mut shell);
    assert_face(&shell, 1500.0, 1, "the copy stays");
    let definitions = shell.app().document_snapshot().definitions().count();
    assert_eq!(definitions, 2, "the copy's and the face's");

    let id = CollectionId(1);
    let name = "kept".into();
    let kept = vec![
        CanonicalCommand::CreateCollection { id, name },
        CanonicalCommand::SetCollectionOccurrences {
            id,
            occurrence_ids: vec![OccurrenceId(3)],
        },
    ];
    let mut shell = stored(&sides, kept);
    close(&mut shell);
    assert_no_face(&shell, 5, "the held side is not used");
}

/// What the program draws is its own: used up, it would come back with the next run.
#[test]
fn lines_of_the_program_are_left_to_it_and_drawn_ones_close_in_its_document() {
    // The side the program draws lies beside its box, on the ground.
    let source = "box(\"part\", (100, 60, 20))\n\
                  profile_part(\"side\", points=[(20, -40), (70, -40)])\n";
    let mut shell = from_above(program_document_of(source, 2, 1));
    shell.press_key(Key::L);
    for [x, y] in [[70.0, -40.0], [70.0, -10.0], [20.0, -10.0], [20.0, -40.0]] {
        click(&mut shell, v(x, y, 0.0));
    }
    shell.press_key(Key::Escape);
    assert_no_face(&shell, 4, "the program's side is not used");
    assert!(program_owns_the_document(&shell));

    chain(&mut shell, &[[20.0, 10.0], [70.0, 10.0], [70.0, 40.0]]);
    draw(&mut shell, Key::L, &[[70.0, 40.0], [20.0, 10.0]]);
    assert_face(&shell, 750.0, 4, "drawn lines");
    assert!(program_owns_the_document(&shell));
    shell.press_key(Key::P);
    typed(&mut shell, "-5");
    assert!(program_owns_the_document(&shell));
    let [(volume, _)] = solids(&shell).unwrap()[..] else {
        panic!("{}", shell.app().action_digest())
    };
    assert_close(volume, 120_000.0 - 3750.0, 1e-6, "cut by the program");
}
