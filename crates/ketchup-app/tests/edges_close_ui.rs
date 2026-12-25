//! Lines and arcs are edges; edges that close make a face (R1223og-DR-G3, R1223og-DR-G4).

use crate::group_copy_ui::tap_ctrl;
use crate::group_shapes_ui::{drawn_outlines, grouped, moved, open_groups, placed};
use crate::harness::{Shell, ctrl};
use crate::solids_by_hand::{
    Bounds, assert_close, boxed_with, click, empty, point_at, program_document_of,
    program_owns_the_document, solids, typed, v,
};
use crate::typed_values_ui::lines;
use eframe::egui::{self, Key, accesskit::Role};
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

/// The ends of a line and the shifts of the parts that show it.
type LineAndPlaces = ([[f64; 2]; 2], &'static [[f64; 2]]);

/// A document with `lines` and what `more` adds.
fn stored(lines: &[LineAndPlaces], more: Vec<CanonicalCommand>) -> Shell {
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
    const HERE: &[[f64; 2]] = &[[0.0, 0.0]];
    let sides: [LineAndPlaces; 3] = [
        ([[0.0, 0.0], [50.0, 0.0]], &[[0.0, 0.0], [0.0, 45.0]]),
        ([[50.0, 0.0], [50.0, 30.0]], HERE),
        ([[50.0, 30.0], [0.0, 30.0]], HERE),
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

/// The area between a chord `width` long and the arc `height` over it.
fn segment_area(width: f64, height: f64) -> f64 {
    let radius = (width * width / 4.0 + height * height) / (2.0 * height);
    let apothem = radius - height;
    radius * radius * (apothem / radius).acos() - apothem * width / 2.0
}

/// The exact solids the box has after a push of the drawn face by `depth`.
#[track_caller]
fn pushed(shell: &mut Shell, depth: &str) -> f64 {
    shell.press_key(Key::P);
    typed(shell, depth);
    let [(volume, _)] = solids(shell).unwrap()[..] else {
        panic!("{}", shell.app().action_digest())
    };
    volume
}

/// An older arc between the ends of a chain, bowing across it, is a shorter way round than
/// the chain itself.
#[test]
fn a_chain_clicked_shut_closes_over_its_own_lines() {
    let mut shell = above_the_box();
    draw(
        &mut shell,
        Key::A,
        &[[20.0, 30.0], [80.0, 30.0], [50.0, 5.0]],
    );
    let corners = [[80.0, 30.0], [80.0, 10.0], [20.0, 10.0], [20.0, 30.0]];
    draw(&mut shell, Key::L, &corners);
    assert_no_face(&shell, 3, "the arc crosses the third line");
    click(&mut shell, v(80.0, 30.0, 20.0));
    assert_face(&shell, 1200.0, 0, "the rectangle");
    assert_eq!(shell.app().open_profile_edges().len(), 1, "the arc stays");
}

/// The switch of the snap points is about points; an edge is there to be picked.
#[test]
fn a_loose_line_and_a_loose_arc_are_picked_with_the_snap_points_off() {
    let mut shell = above_the_box();
    chain(&mut shell, &[[20.0, 10.0], [70.0, 50.0]]);
    draw(
        &mut shell,
        Key::A,
        &[[30.0, 50.0], [60.0, 50.0], [45.0, 40.0]],
    );
    let [title, snaps] =
        ["face-workflow-title", "face-workflow-snaps"].map(|key| shell.catalog().text(key));
    shell.click_role_and_label(Role::Button, &title);
    shell.click_role_and_label(Role::CheckBox, &snaps);
    assert!(!shell.app().face_workflow_snaps_enabled());
    shell.press_key(Key::Space);
    let picked = |shell: &Shell| {
        let selected = shell.app().selected_reference();
        selected.map(|selected| selected.instance_path.root_occurrence().0)
    };
    for (point, part) in [
        ([30.0, 18.0], 2),
        ([45.0, 40.0], 3),
        // Between the ends of the arc lies the box.
        ([45.0, 50.0], 1),
        ([60.0, 42.0], 2),
        ([80.0, 20.0], 1),
    ] {
        click(&mut shell, v(point[0], point[1], 20.0));
        assert_eq!(picked(&shell), Some(part), "{point:?}");
    }
}

/// An arc taken along by Move is seen where it would stand.
#[test]
fn a_moved_arc_is_seen_at_the_pointer() {
    let mut shell = above_the_box();
    draw(
        &mut shell,
        Key::A,
        &[[20.0, 20.0], [40.0, 20.0], [30.0, 30.0]],
    );
    shell.press_key(Key::M);
    click(&mut shell, v(20.0, 20.0, 20.0));
    point_at(&mut shell, v(60.0, 40.0, 20.0));
    let painted = |shell: &Shell, point: [f64; 2]| {
        let at = shell.app().viewport_position(v(point[0], point[1], 20.0));
        let near = |points: &[egui::Pos2]| points.iter().any(|p| p.distance(at.unwrap()) < 3.0);
        (shell.output_shapes().iter()).any(|clipped| {
            matches!(&clipped.shape, egui::Shape::LineSegment { points, .. } if near(points))
        })
    };
    assert!(painted(&shell, [70.0, 50.0]), "where it would stand");
    assert!(!painted(&shell, [30.0, 30.0]), "where it stood");
    // Ctrl makes a copy of it.
    for copying in [true, false] {
        tap_ctrl(&mut shell);
        shell.settle();
        assert!(painted(&shell, [70.0, 50.0]), "{copying}");
        assert_eq!(painted(&shell, [30.0, 30.0]), copying);
    }
    click(&mut shell, v(60.0, 40.0, 20.0));
    let edges = shell.app().open_profile_edges();
    let [(_, points)] = &edges[..] else {
        panic!("one arc")
    };
    assert!(points[points.len() / 2].distance(v(70.0, 50.0, 20.0)) < 1e-2);
}

const BOX: f64 = 100.0 * 60.0 * 20.0;

#[test]
fn an_arc_is_an_edge_and_the_line_between_its_ends_makes_a_face() {
    let mut shell = from_above(boxed_with(ScriptedFileDialogs::new()));
    let undo = shell.app().undo_step_count();
    draw(&mut shell, Key::A, &[[20.0, 20.0], [60.0, 20.0]]);
    let label = |shell: &Shell, key: &str| shell.paints_text(&shell.catalog().text(key));
    assert!(label(&shell, "value-label-bulge"));
    click(&mut shell, v(40.0, 35.0, 20.0));
    assert_no_face(&shell, 0, "an arc");
    let edges = shell.app().open_profile_edges();
    let [(edge, points)] = &edges[..] else {
        panic!("one arc")
    };
    assert!(points.len() > 16, "painted as it bends");
    let part = |shell: &Shell| {
        let selected = shell.app().selected_reference();
        selected.map(|selected| selected.definition_id)
    };
    assert_eq!(part(&shell), Some(edge.definition_id), "selected");
    // The next click begins another arc, whose end has a distance.
    click(&mut shell, v(80.0, 50.0, 20.0));
    assert!(label(&shell, "value-label-distance"));

    // It is pointed at and selected where it bends, not along its chord.
    shell.press_key(Key::Space);
    // The square about it is still the box.
    click(&mut shell, v(57.0, 32.0, 20.0));
    assert_ne!(part(&shell), Some(edge.definition_id));
    click(&mut shell, v(40.0, 35.0, 20.0));
    assert_eq!(part(&shell), Some(edge.definition_id));

    draw(&mut shell, Key::L, &[[60.0, 20.0], [20.0, 20.0]]);
    let area = segment_area(40.0, 15.0);
    assert_face(&shell, area, 0, "closed");
    assert_eq!(shell.app().open_profile_edges().len(), 0);
    assert_eq!(shell.app().undo_step_count(), undo + 2);
    let volume = pushed(&mut shell, "-5");
    assert_close(volume, BOX - area * 5.0, 1e-5, "the pocket");
}

/// The rectangle about a slanting line, open and seen from above, does not hide the face
/// it is drawn on.
#[test]
fn an_open_line_hides_nothing_beside_it() {
    let mut shell = above_the_box();
    let id = |shell: &Shell| {
        let selected = shell.app().selected_reference();
        selected.map(|selected| selected.instance_path.root_occurrence().0)
    };
    chain(&mut shell, &[[20.0, 10.0], [70.0, 50.0]]);
    shell.press_key(Key::Space);
    for (point, part) in [([30.0, 40.0], 1), ([45.0, 30.0], 2), ([60.0, 20.0], 1)] {
        click(&mut shell, v(point[0], point[1], 20.0));
        assert_eq!(id(&shell), Some(part), "{point:?}");
    }
}

/// The arc that closes a face is corrected by its bulge like one drawn alone.
#[test]
fn two_arcs_make_a_face_and_the_bulge_of_the_last_is_corrected() {
    let mut shell = above_the_box();
    draw(
        &mut shell,
        Key::A,
        &[[20.0, 30.0], [60.0, 30.0], [40.0, 45.0]],
    );
    typed(&mut shell, "20");
    for point in [[60.0, 30.0], [20.0, 30.0], [40.0, 20.0]] {
        click(&mut shell, v(point[0], point[1], 20.0));
    }
    let half_disc = std::f64::consts::PI * 200.0;
    assert_face(&shell, half_disc + segment_area(40.0, 10.0), 0, "a lens");
    let undo = shell.app().undo_step_count();
    typed(&mut shell, "15");
    assert_face(&shell, half_disc + segment_area(40.0, 15.0), 0, "corrected");
    assert_eq!(shell.app().undo_step_count(), undo);
    for (left, edges) in [(1, 1), (0, 0)] {
        shell.key(Key::Z, ctrl());
        assert_no_face(&shell, 0, "undone");
        assert_eq!(shell.app().open_profile_edges().len(), edges, "{left} left");
    }
}

/// Lines and arcs in one go, the keys L and A in between, in a document of a program.
#[test]
fn a_chain_goes_on_with_the_other_tool_and_closes_as_one_outline() {
    let source = "box(\"part\", (100, 60, 20))\n";
    let mut shell = from_above(program_document_of(source, 1, 1));
    let undo = shell.app().undo_step_count();
    let top = |shell: &mut Shell, points: &[[f64; 2]]| {
        for [x, y] in points {
            click(shell, v(*x, *y, 20.0));
        }
    };
    shell.press_key(Key::L);
    top(&mut shell, &[[20.0, 10.0], [60.0, 10.0]]);
    shell.press_key(Key::A);
    top(&mut shell, &[[60.0, 40.0], [75.0, 25.0]]);
    // An arc follows an arc, too; Ctrl+Z drops the one whose end is placed.
    let drawn = shell.app().canonical_digest();
    top(&mut shell, &[[30.0, 40.0]]);
    shell.key(Key::Z, ctrl());
    assert_eq!(shell.app().canonical_digest(), drawn, "the arc in progress");
    assert_eq!(shell.app().open_profile_edges().len(), 2);
    shell.press_key(Key::L);
    top(&mut shell, &[[60.0, 40.0], [20.0, 40.0]]);
    assert_eq!(shell.app().undo_step_count(), undo + 3);
    shell.press_key(Key::A);
    top(&mut shell, &[[20.0, 10.0]]);
    top(&mut shell, &[[5.0, 25.0]]);
    let area = 1200.0 + std::f64::consts::PI * 225.0;
    assert_face(&shell, area, 0, "a stadium");
    assert_eq!(shell.app().undo_step_count(), undo + 4, "a step per edge");
    let volume = pushed(&mut shell, "-5");
    assert_close(volume, BOX - area * 5.0, 1e-5, "the pocket");
    assert!(program_owns_the_document(&shell));
}

/// Beside the box an arc begun anew lies on the ground; one that goes on from a chain stays
/// in its plane.
#[test]
fn an_arc_stays_in_the_plane_of_its_chain() {
    let mut shell = above_the_box();
    shell.click_menu_command("menu-view", AppCommand::ZoomOut);
    shell.close_menu("menu-view");
    draw(&mut shell, Key::L, &[[20.0, 50.0], [80.0, 50.0]]);
    shell.press_key(Key::A);
    click(&mut shell, v(80.0, 80.0, 20.0));
    click(&mut shell, v(95.0, 65.0, 20.0));
    let edges = shell.app().open_profile_edges();
    let (_, arc) = edges.last().unwrap();
    assert!(arc.len() > 2);
    assert!(arc.iter().all(|point| (point.z - 20.0).abs() < 1e-6));

    // Chosen again, the tool begins anew: this is only a first point.
    shell.press_key(Key::A);
    let before = shell.app().canonical_digest();
    click(&mut shell, v(20.0, 80.0, 0.0));
    click(&mut shell, v(20.0, 70.0, 0.0));
    assert_eq!(shell.app().canonical_digest(), before);
    click(&mut shell, v(25.0, 75.0, 0.0));
    let edges = shell.app().open_profile_edges();
    let (_, arc) = edges.last().unwrap();
    assert!(arc.iter().all(|point| point.z.abs() < 1e-6), "the ground");
}

/// The end of an arc takes a distance, an offset or a length and an angle, as a line does,
/// also in an upright plane.
#[test]
fn the_end_and_the_bulge_of_an_arc_are_typed() {
    for (view, across, up) in [
        (AppCommand::ViewTop, v(1.0, 0.0, 0.0), v(0.0, 1.0, 0.0)),
        (AppCommand::ViewFront, v(1.0, 0.0, 0.0), v(0.0, 0.0, 1.0)),
    ] {
        for (value, [x, y]) in [
            ("50", [50.0, 0.0]),
            ("30;40", [30.0, 40.0]),
            ("20<90", [0.0, 20.0]),
        ] {
            let mut shell = empty();
            shell.click_menu_command("menu-view", view);
            shell.close_menu("menu-view");
            shell.press_key(Key::A);
            let start = across * 10.0 + up * 5.0;
            click(&mut shell, start);
            point_at(&mut shell, start + across * 20.0);
            typed(&mut shell, "0;0;7");
            let flat = view == AppCommand::ViewFront;
            let said = shell.catalog().text("digest-shape-not-flat");
            assert_eq!(shell.app().action_digest() == said, !flat, "off the plane");
            if flat {
                // Upwards is in this plane; start again.
                shell.press_key(Key::Escape);
                shell.press_key(Key::A);
                click(&mut shell, start);
                point_at(&mut shell, start + across * 20.0);
            }
            typed(&mut shell, value);
            typed(&mut shell, "4");
            let what = format!("{value}: {}", shell.app().action_digest());
            let end = start + across * x + up * y;
            let edges = shell.app().open_profile_edges();
            let [(_, points)] = &edges[..] else {
                panic!("{what}: one arc")
            };
            assert!(points[0].distance(start) < 1e-3, "{what}");
            assert!((points[0] - points[points.len() - 1]).distance(start - end) < 1e-6);
            let middle = points[points.len() / 2];
            let half = points[0] * 0.5 + points[points.len() - 1] * 0.5;
            assert!((middle.distance(half) - 4.0).abs() < 1e-6, "{what}");
        }
    }
}

/// An arc that leaves a line smoothly comes to a point with it: a face like any other.
#[test]
fn an_arc_tangent_to_a_side_closes_a_pointed_face_that_can_be_pushed() {
    let mut shell = from_above(boxed_with(ScriptedFileDialogs::new()));
    draw(
        &mut shell,
        Key::L,
        &[[20.0, 10.0], [60.0, 10.0], [60.0, 40.0]],
    );
    shell.press_key(Key::A);
    click(&mut shell, v(20.0, 10.0, 20.0));
    point_at(&mut shell, v(45.0, 18.0, 20.0));
    typed(&mut shell, "25/3");
    let radius: f64 = 125.0 / 3.0;
    let under = 20.0 * (35.0 / 3.0) + radius * radius / 2.0 * (40.0 / radius).asin();
    let area = 40.0 * radius - under;
    assert_face(&shell, area, 0, "a spandrel");
    let volume = pushed(&mut shell, "-5");
    assert_close(volume, BOX - area * 5.0, 1e-5, "the pocket");
}
