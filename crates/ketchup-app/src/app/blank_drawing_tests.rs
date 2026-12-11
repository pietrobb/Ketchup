//! A project started with no drawing, in a headless window (capability review 2026-12-09
//! run 1444): Draw into drawing makes an empty drawing lying as a plan with layer 0, one
//! Undo step, and the lines drawn into it are picked, grouped and given a lineweight and a
//! linetype as those of an imported DWG are.
use super::underlay_transform_tests::{click, point, press, shell_of};
use crate::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ketchup_model::underlay::drawn::{AddedObject, DrawnShape};
use ketchup_program::CancelToken;

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

fn picked(harness: &Harness<'_, KetchupApp>) -> Vec<u32> {
    (harness.state().selection.underlay_objects().iter())
        .copied()
        .collect()
}

fn click_with(
    harness: &mut Harness<'_, KetchupApp>,
    world: Vec3,
    (button, modifiers): (egui::PointerButton, egui::Modifiers),
) {
    harness.input_mut().modifiers = modifiers;
    let screen = point(harness, world);
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: screen,
            button,
            pressed,
            modifiers,
        });
        harness.step();
    }
    harness.input_mut().modifiers = egui::Modifiers::NONE;
}

fn shift_click(harness: &mut Harness<'_, KetchupApp>, world: Vec3) {
    let shift = (egui::PointerButton::Primary, egui::Modifiers::SHIFT);
    click_with(harness, world, shift);
}

/// The right-click menu's `submenu`, its `item` chosen.
fn menu(harness: &mut Harness<'_, KetchupApp>, at: Vec3, submenu: &str, item: &str) {
    let right = (egui::PointerButton::Secondary, egui::Modifiers::NONE);
    click_with(harness, at, right);
    settle(harness);
    // A submenu's button reads its name with an arrow after it.
    harness.get_by_label(&format!("{submenu} \u{23F5}")).click();
    settle(harness);
    harness.get_by_label(item).click();
    settle(harness);
}

/// The layers and shapes drawn into the only drawing.
fn drawn(app: &KetchupApp) -> Vec<(String, DrawnShape)> {
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    (underlay.edits.added.iter())
        .filter_map(|added| match added {
            AddedObject::Drawn { layer, shape } => Some((layer.clone(), shape.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn draw_into_drawing_in_a_project_with_no_drawing_makes_one_and_draws_into_it() {
    let blank = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false);
    let mut harness = shell_of(blank);
    let definitions = harness.state().document.current().definitions().count();
    let undo = harness.state().undo_step_count();
    assert_eq!(harness.state().document.current().underlays().count(), 0);
    assert!(
        harness
            .state()
            .command_enabled(AppCommand::DrawIntoUnderlay)
    );

    harness
        .state_mut()
        .dispatch_command(AppCommand::DrawIntoUnderlay);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(app.digest.contains("no drawing"), "{}", app.digest);
    assert_eq!(app.active_tool, ActiveTool::Line);
    let snapshot = app.document.current();
    let underlays: Vec<_> = snapshot.underlays().collect();
    assert_eq!(underlays.len(), 1);
    assert_eq!(underlays[0].name, "Drawing");
    assert!(underlays[0].lies_flat());
    let layers: Vec<_> = (underlays[0].layers.iter())
        .map(|layer| layer.name.clone())
        .collect();
    assert_eq!(layers, ["0"]);
    assert!(app.underlay_draw_target().is_some());

    // Two lines, 200 mm long, 100 mm apart.
    let at = |x: f64, y: f64| Vec3::new(x, y, 0.0);
    click(&mut harness, at(0.0, 0.0));
    click(&mut harness, at(200.0, 0.0));
    press(&mut harness, egui::Key::Escape);
    harness.state_mut().dispatch_command(AppCommand::Line);
    click(&mut harness, at(0.0, 100.0));
    click(&mut harness, at(200.0, 100.0));
    press(&mut harness, egui::Key::Escape);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 3, "{}", app.digest);
    assert_eq!(app.document.current().definitions().count(), definitions);
    let shapes = drawn(app);
    assert_eq!(shapes.len(), 2, "{shapes:?}");
    assert!(shapes.iter().all(|(layer, _)| layer == "0"), "{shapes:?}");

    // Picked as objects of a drawing, grouped with Ctrl+G, given a lineweight and a linetype.
    harness.state_mut().dispatch_command(AppCommand::Select);
    settle(&mut harness);
    click(&mut harness, at(100.0, 0.0));
    settle(&mut harness);
    shift_click(&mut harness, at(100.0, 100.0));
    settle(&mut harness);
    let lines = picked(&harness);
    assert_eq!(lines.len(), 2, "{}", harness.state().digest);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::G);
    settle(&mut harness);
    assert_eq!(harness.state().undo_step_count(), undo + 4);

    let half = harness.state().lineweight_label(50);
    menu(&mut harness, at(100.0, 0.0), "Lineweight", &half);
    menu(&mut harness, at(100.0, 0.0), "Linetype", "Dashed");
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 6, "{}", app.digest);
    let snapshot = app.document.current();
    let edits = &snapshot.underlays().next().unwrap().edits;
    for line in &lines {
        assert_eq!(edits.weighted_objects.get(line), Some(&50));
        assert_eq!(
            (edits.linetyped_objects.get(line)).and_then(|given| given.name.clone()),
            Some("DASHED".to_owned())
        );
    }

    // Saved and opened again, it is written to DXF from an empty drawing: the two lines as
    // LINEs of layer 0 with lineweight 0.50, dashed, one GROUP of both.
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("blank.ketchup");
    assert!(
        harness.state_mut().save_document_to(&path),
        "{}",
        harness.state().action_digest()
    );
    let mut reopened = KetchupApp::with_catalog_and_initial_box(LocaleCatalog::english(), false);
    assert!(
        reopened.open_document_from(&path),
        "{}",
        reopened.action_digest()
    );
    assert_eq!(
        reopened.canonical_digest(),
        harness.state().canonical_digest()
    );
    let id = reopened.document.current().underlays().next().unwrap().id;
    let output = directory.path().join("blank.dxf");
    reopened
        .export_underlay_dxf_to(id, None, &output, None, &CancelToken::default())
        .unwrap();
    let written = std::fs::read_to_string(&output).unwrap();
    let pairs: Vec<(String, String)> = {
        let lines: Vec<&str> = written.lines().map(str::trim).collect();
        (lines.chunks(2))
            .map(|pair| (pair[0].to_owned(), pair.get(1).unwrap_or(&"").to_string()))
            .collect()
    };
    let entities: Vec<&[(String, String)]> = pairs
        .split(|(code, _)| code == "0")
        .filter(|entity| !entity.is_empty())
        .collect();
    let has = |entity: &[(String, String)], code: &str, value: &str| {
        entity.iter().any(|(c, v)| c == code && v == value)
    };
    // An entity's own groups follow the "0" pair its type is in, which split drops: a LINE
    // is the one with an AcDbLine subclass marker.
    let written_lines: Vec<_> = entities
        .iter()
        .filter(|entity| has(entity, "100", "AcDbLine"))
        .collect();
    assert_eq!(written_lines.len(), 2, "{written}");
    for line in &written_lines {
        assert!(has(line, "8", "0"), "{line:?}");
        assert!(has(line, "370", "50"), "{line:?}");
        assert!(has(line, "6", "DASHED"), "{line:?}");
    }
    let groups: Vec<_> = entities
        .iter()
        .filter(|entity| has(entity, "100", "AcDbGroup"))
        .collect();
    assert_eq!(groups.len(), 1, "{written}");
    let members = groups[0].iter().filter(|(code, _)| code == "340").count();
    assert_eq!(members, 2, "{:?}", groups[0]);
}

/// A document with a drawing to draw into makes no other: nothing selected, Draw into
/// drawing draws into that one (Peťo 2026-12-11, bod 11: it used to stay off).
#[test]
fn a_project_with_a_drawing_gets_no_blank_one() {
    let mut harness = shell_of(super::underlay_snapping_tests::imported_alone_with(""));
    harness.state_mut().selection.clear();
    let undo = harness.state().undo_step_count();
    harness
        .state_mut()
        .dispatch_command(AppCommand::DrawIntoUnderlay);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo);
    assert_eq!(app.document.current().underlays().count(), 1);
    let only = app.document.current().underlays().next().unwrap().id;
    assert_eq!(
        app.underlay_draw_target().map(|target| target.underlay),
        Some(only)
    );
}
