//! Offset draws a new outline beside the selected one, which stays, and the new one is
//! pushed and pulled as any drawn shape is (review R1223og-PP-9, R1223og-PP-15).
use crate::group_shapes_ui::drawn_outlines;
use crate::harness::{Shell, ctrl};
use crate::solids_by_hand::{
    assert_close, bounds_of, boxed_with, click, draw_upright, empty, idle, placed_solids, point_at,
    program_document, program_owns_the_document, solids, typed, v,
};

use eframe::egui::Key;
use ketchup_app::{AppCommand, dialogs::ScriptedFileDialogs};
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, DefinitionId, Dimension, DocumentStore, FeatureId, FeatureKind,
    OccurrenceId, Transform,
};
use std::f64::consts::PI;

/// Draws a circle of radius 15 or a hexagon of radius 12 about the origin.
fn draw_round(shell: &mut Shell, tool: Key, radius: &str) {
    if tool == Key::N {
        shell.click_command(AppCommand::Polygon);
    } else {
        shell.press_key(tool);
    }
    click(shell, v(0.0, 0.0, 0.0));
    point_at(shell, v(15.0, 0.0, 0.0));
    typed(shell, radius);
}

/// Pulls the outline just drawn by `distance`; the volume of the one solid there is then.
fn pulled(shell: &mut Shell, distance: &str) -> f64 {
    shell.press_key(Key::P);
    typed(shell, distance);
    let what = shell.app().action_digest().to_owned();
    let [(volume, _)] = solids(shell).unwrap()[..] else {
        panic!("one solid: {what}")
    };
    volume
}

/// Offset took neither a circle nor an ellipse nor an upright rectangle (PP-13), and what
/// it made could not be pulled and stood in place of the drawn outline (PP-9).
#[test]
fn an_offset_is_a_new_outline_that_can_be_pulled_and_the_drawn_one_stays() {
    // Perimeter of a 20 x 10 ellipse is 96.884.
    let hexagon = 1.5 * 3.0_f64.sqrt() * 144.0;
    for (tool, plane, distance, expected, precision) in [
        (Key::C, None, "5", PI * 400.0, 1e-5),
        (Key::C, None, "-5", PI * 100.0, 1e-5),
        (Key::C, Some(Key::ArrowLeft), "5", PI * 400.0, 1e-5),
        (Key::N, None, "10", hexagon + 720.0 + PI * 100.0, 1e-5),
        (
            Key::N,
            None,
            "-5",
            hexagon - 360.0 + 25.0 * 2.0 * 3.0_f64.sqrt(),
            1e-5,
        ),
        (
            Key::R,
            Some(Key::ArrowRight),
            "5",
            30.0 * 24.0 + 108.0 * 5.0 + PI * 25.0,
            1e-5,
        ),
        (
            Key::E,
            Some(Key::ArrowLeft),
            "5",
            PI * 200.0 + 96.884 * 5.0 + PI * 25.0,
            1e-3,
        ),
    ] {
        let mut shell = empty();
        if let Some(plane) = plane {
            draw_upright(&mut shell, tool, plane);
        } else {
            draw_round(&mut shell, tool, if tool == Key::N { "12" } else { "15" });
        }
        let [(before, ..)] = drawn_outlines(&shell)[..] else {
            panic!("one outline")
        };
        let undo = shell.app().undo_step_count();
        shell.press_key(Key::F);
        typed(&mut shell, distance);
        let what = format!("{tool:?} {plane:?}: {}", shell.app().action_digest());
        assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
        let [(drawn, ..), (offset, ..)] = drawn_outlines(&shell)[..] else {
            panic!("{what}")
        };
        assert_eq!(drawn, before, "{what}");
        assert_close(offset, expected, precision, &what);
        let volume = pulled(&mut shell, "20");
        let what = format!("{what}: {}", shell.app().action_digest());
        assert_close(volume, offset * 20.0, 1e-5, &what);
        assert_eq!(drawn_outlines(&shell).len(), 1, "{what}");
    }
}

/// A ring: the outer outline is pulled, the one inside it, selected as a part, is pushed
/// through. The value typed for it corrected the pull before it.
#[test]
fn a_ring_is_an_outline_and_its_offset() {
    let mut shell = empty();
    draw_round(&mut shell, Key::C, "15");
    let outer = drawn_outlines(&shell)[0].2;
    shell.press_key(Key::F);
    typed(&mut shell, "-5");
    let inner = drawn_outlines(&shell)[1].2;
    assert!(shell.app_mut().headless_select_occurrence(outer));
    assert_close(pulled(&mut shell, "20"), PI * 4500.0, 1e-5, "outer");
    point_at(&mut shell, v(60.0, -40.0, 0.0));
    assert!(shell.app_mut().headless_select_occurrence(inner));
    let ring = pulled(&mut shell, "20");
    let what = shell.app().action_digest().to_owned();
    assert_close(ring, PI * 2500.0, 1e-5, &what);
}

/// Offset keeps the program in charge, and the outline it draws becomes a part of it
/// (PP-15).
#[test]
fn an_offset_in_a_program_document_leaves_the_program_in_charge() {
    let mut shell = program_document("box(\"a\", (100, 60, 20))\n", 1);
    shell.press_key(Key::R);
    click(&mut shell, v(0.0, -20.0, 0.0));
    click(&mut shell, v(40.0, -50.0, 0.0));
    let area = drawn_outlines(&shell)[0].0;
    assert_close(area, 1200.0, 1e-6, "drawn");
    shell.press_key(Key::F);
    typed(&mut shell, "-5");
    assert!(program_owns_the_document(&shell), "the offset");
    assert_close(drawn_outlines(&shell)[1].0, 600.0, 1e-6, "offset");
    shell.press_key(Key::P);
    typed(&mut shell, "10");
    let what = shell.app().action_digest().to_owned();
    assert!(program_owns_the_document(&shell), "{what}");
    let solids = placed_solids(&shell.app().document_snapshot()).unwrap();
    let small = (solids.iter()).find(|solid| solid.volume_mm3 < 100_000.0);
    let small = small.unwrap_or_else(|| panic!("{what}"));
    assert_close(small.volume_mm3, 6000.0, 1e-5, &what);
    let bounds = bounds_of(&small.points).unwrap();
    assert_close(bounds[0][0], 5.0, 1e-6, &what);
    assert_close(bounds[1][1], -25.0, 1e-6, &what);
}

/// A distance with no outline says why, changes nothing and keeps the tool and the value.
#[test]
fn an_offset_that_leaves_no_outline_says_why() {
    // Two squares joined by a bar 4 wide.
    let dumbbell = [
        [0.0, 0.0],
        [20.0, 0.0],
        [20.0, 8.0],
        [40.0, 8.0],
        [40.0, 0.0],
        [60.0, 0.0],
        [60.0, 20.0],
        [40.0, 20.0],
        [40.0, 12.0],
        [20.0, 12.0],
        [20.0, 20.0],
        [0.0, 20.0],
    ];
    for (distance, key) in [
        ("0", "digest-planar-offset-zero"),
        ("-10", "digest-planar-offset-collapses"),
    ] {
        let mut shell = empty();
        assert!((shell.app_mut()).create_closed_polyline(dumbbell.to_vec()));
        shell.settle();
        let before = shell.app().canonical_digest();
        shell.press_key(Key::F);
        typed(&mut shell, distance);
        assert_eq!(shell.app().action_digest(), shell.catalog().text(key));
        assert_eq!(shell.app().canonical_digest(), before, "{distance}");
        shell.key(Key::A, ctrl());
        typed(&mut shell, "-1");
        let drawn = drawn_outlines(&shell);
        assert_eq!(drawn.len(), 2, "{}", shell.app().action_digest());
        // Twelve corners: eight closed, four opened by the offset.
        let area = 880.0 - 192.0 + 8.0 - PI;
        assert_close(drawn[1].0, area, 1e-6, distance);
    }
}

/// An outline that falls apart is drawn as its pieces, one whose mouth closes as the outline
/// round it and the hole inside, each a part that is pulled on its own; one Undo step.
#[test]
fn an_offset_of_several_outlines_draws_every_one() {
    let ring = [
        [0.0, 0.0],
        [60.0, 0.0],
        [60.0, 60.0],
        [32.0, 60.0],
        [32.0, 40.0],
        [45.0, 40.0],
        [45.0, 15.0],
        [15.0, 15.0],
        [15.0, 40.0],
        [28.0, 40.0],
        [28.0, 60.0],
        [0.0, 60.0],
    ];
    // Where the mouth was 4 wide, the corners' circles leave a round dip at either end.
    let dip = 8.0 - 2.0 * PI;
    let expected = [4080.0 + 4.0 * PI - dip, 546.0 + dip];
    let mut shell = empty();
    assert!((shell.app_mut()).create_closed_polyline(ring.to_vec()));
    shell.settle();
    let undo = shell.app().undo_step_count();
    shell.press_key(Key::F);
    typed(&mut shell, "2");
    let what = shell.app().action_digest().to_owned();
    assert_eq!(shell.app().undo_step_count(), undo + 1, "{what}");
    let drawn = drawn_outlines(&shell);
    assert_eq!(drawn.len(), 3, "{what}");
    for (outline, expected) in drawn[1..].iter().zip(expected) {
        assert_close(outline.0, expected, 1e-6, &what);
    }
    // The outline round it is selected and pulled; the hole is pushed through it.
    assert_close(pulled(&mut shell, "10"), expected[0] * 10.0, 1e-5, "outer");
    let inner = drawn[2].2;
    point_at(&mut shell, v(80.0, -40.0, 0.0));
    assert!(shell.app_mut().headless_select_occurrence(inner));
    let left = pulled(&mut shell, "10");
    assert_close(left, (expected[0] - expected[1]) * 10.0, 1e-5, "ring");
}

/// An ellipse 20 x 10 bends as tightly as 5 at its ends; shrunk by more it was refused.
#[test]
fn an_ellipse_shrunk_past_its_tightest_bend_is_pulled() {
    let mut shell = empty();
    draw_upright(&mut shell, Key::E, Key::ArrowLeft);
    let before = drawn_outlines(&shell)[0].0;
    shell.press_key(Key::F);
    typed(&mut shell, "-7");
    let what = shell.app().action_digest().to_owned();
    let drawn = drawn_outlines(&shell);
    assert_eq!(drawn.len(), 2, "{what}");
    assert!(drawn[1].0 > 0.0 && drawn[1].0 < before / 4.0, "{what}");
    let volume = pulled(&mut shell, "20");
    assert_close(volume, drawn[1].0 * 20.0, 1e-5, &what);
}

/// A file from before, with the offset kept as a feature of its outline, opens and shows
/// the surface.
#[test]
fn an_old_offset_feature_opens_and_is_shown() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("old-offset.ketchup");
    let corners = [[120.0, 0.0], [220.0, 0.0], [220.0, 60.0], [120.0, 60.0]];
    let feature = |id, kind| CanonicalCommand::CreateFeature {
        id: FeatureId(id),
        definition_id: DefinitionId(1),
        name: "Offset".into(),
        kind,
    };
    let mut document = DocumentStore::new();
    let commands = vec![
        CanonicalCommand::CreateDefinition {
            id: DefinitionId(1),
            name: "Offset".into(),
        },
        feature(1, FeatureKind::polygon(&corners)),
        feature(
            2,
            FeatureKind::PlanarOffset {
                profile: FeatureId(1),
                distance: Dimension::new("-5".to_owned(), -5.0).unwrap(),
            },
        ),
        CanonicalCommand::CreateOccurrence {
            id: OccurrenceId(1),
            definition_id: DefinitionId(1),
            name: "Offset #1".into(),
            transform: Transform::identity(),
            parent: None,
            tags: Default::default(),
            visible: true,
        },
    ];
    document.apply_batch(&CommandBatch::new(commands)).unwrap();
    ketchup_model::persistence::save_atomic(&path, &document.current()).unwrap();
    let mut shell = boxed_with(ScriptedFileDialogs::new().queue_open(&path));
    shell.click_menu_command("menu-file", AppCommand::Open);
    idle(&mut shell);
    let digest = document.current().canonical_digest();
    assert_eq!(shell.app().canonical_digest(), digest);
    assert_eq!(shell.app().exact_render_body_count(), 1);
}
