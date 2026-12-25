//! Values typed after a copying Move of objects of a drawing: `3x`, `/4`, a distance and a
//! vector make its copies again in the same Undo step, as those of parts (R1223og-UL-G9).
use super::underlay_transform_tests::{click, point, press, shell};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::underlay::drawn::AddedObject;

/// How far each copy in the drawing lies from its original.
fn copies(app: &KetchupApp) -> Vec<[f64; 2]> {
    let snapshot = app.document.current();
    let added = &snapshot.underlays().next().unwrap().edits.added;
    let way = |object: &AddedObject| match object {
        AddedObject::Copy { map, .. } => {
            [map[0][2], map[1][2]].map(|way| (way * 1e6).round() / 1e6)
        }
        other => panic!("not a copy: {other:?}"),
    };
    added.iter().map(way).collect()
}

fn type_value(harness: &mut Harness<'_, KetchupApp>, value: &str) {
    let typed = egui::Event::Text(value.to_owned());
    harness.input_mut().events.push(typed);
    harness.step();
    press(harness, egui::Key::Enter);
    harness.step();
}

/// A window in which the wall of the drawing was copied 100 mm down with Move and Ctrl.
fn wall_copied() -> Harness<'static, KetchupApp> {
    let mut harness = shell();
    click(&mut harness, Vec3::new(100.0, 20.0, 0.0));
    harness.state_mut().dispatch_command(AppCommand::Move);
    harness.input_mut().modifiers = egui::Modifiers::COMMAND;
    click(&mut harness, Vec3::new(240.0, 20.0, 0.0));
    harness.input_mut().modifiers = egui::Modifiers::NONE;
    point(&mut harness, Vec3::new(240.0, -80.0, 0.0));
    type_value(&mut harness, "0;-100;0");
    let app = harness.state();
    assert_eq!(copies(app), [[0.0, -100.0]], "{}", app.digest);
    harness
}

#[test]
fn typed_values_make_the_copies_of_drawing_objects_again_in_one_undo_step() {
    let mut harness = wall_copied();
    let undo = harness.state().undo_step_count();
    let picked = harness.state().picked_underlay_objects();
    let steps: [(&str, &[[f64; 2]]); 6] = [
        ("3x", &[[0.0, -100.0], [0.0, -200.0], [0.0, -300.0]]),
        (
            "/4",
            &[[0.0, -25.0], [0.0, -50.0], [0.0, -75.0], [0.0, -100.0]],
        ),
        // The way corrected, as many copies as before.
        (
            "200",
            &[[0.0, -50.0], [0.0, -100.0], [0.0, -150.0], [0.0, -200.0]],
        ),
        ("x2", &[[0.0, -200.0], [0.0, -400.0]]),
        ("30;40;0", &[[30.0, 40.0], [60.0, 80.0]]),
        ("1x", &[[30.0, 40.0]]),
    ];
    for (value, expected) in steps {
        type_value(&mut harness, value);
        let app = harness.state();
        assert_eq!(copies(app), expected, "{value}: {}", app.digest);
        assert_eq!(app.undo_step_count(), undo, "{value}");
        assert_eq!(app.picked_underlay_objects(), picked, "{value}");
    }
    assert!(harness.state_mut().undo());
    assert_eq!(copies(harness.state()), [[0.0; 2]; 0]);
    assert_eq!(harness.state().undo_step_count(), undo - 1);
}

#[test]
fn copies_of_drawing_objects_are_not_made_again_too_many_or_after_another_edit() {
    let mut harness = wall_copied();
    let digest = harness.state().canonical_digest();
    let undo = harness.state().undo_step_count();
    type_value(&mut harness, "600x");
    let app = harness.state();
    assert!(app.digest.contains("512"), "{}", app.digest);
    assert_eq!(app.canonical_digest(), digest);
    assert_eq!(app.undo_step_count(), undo);
    // Refused, the copy can still be made again.
    type_value(&mut harness, "2x");
    assert_eq!(
        copies(harness.state()),
        [[0.0, -100.0], [0.0, -200.0]],
        "{}",
        harness.state().digest
    );

    // Undone, there is no copy to make again.
    assert!(harness.state_mut().undo());
    type_value(&mut harness, "3x");
    let app = harness.state();
    assert_eq!(copies(app), [[0.0; 2]; 0]);
    let unavailable = app.catalog.text("digest-copy-array-unavailable");
    assert_eq!(app.digest, unavailable);
}

/// Copies that do not fit into a drawing are refused by the reason, and the copy made stays.
#[test]
fn a_refused_array_of_drawing_objects_leaves_the_copy_there() {
    let mut harness = wall_copied();
    let digest = harness.state().canonical_digest();
    let app = harness.state_mut();
    let mut copied = app.current_drawing_copy().expect("a copy to make again");
    copied.ids = vec![u32::MAX];
    assert!(!app.copy_drawing_objects_again(copied));
    assert_eq!(app.canonical_digest(), digest, "{}", app.digest);
    type_value(&mut harness, "2x");
    assert_eq!(copies(harness.state()).len(), 2);
}
