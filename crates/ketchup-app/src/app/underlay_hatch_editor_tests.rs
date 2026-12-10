//! The pattern editor of the Hatch card in a headless window (PeĹĄo 2026-12-08, bod 11): with
//! no `.PAT` file loaded, a pattern of one's own is written on the card, saved to the style
//! library, chosen and given to a hatch; an offered one is taken into the editor, changed
//! and saved again.
use super::underlay_hatch_card::HatchChoice;
use super::underlay_hatch_card_tests::{SQUARE, pick_hatch};
use super::underlay_hatch_editor::{OwnPatternError, own_hatch_pattern};
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::shell_of;
use crate::*;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

fn type_into(harness: &mut Harness<'_, KetchupApp>, role: Role, key: &str, text: &str) {
    let label = harness.state().catalog.text(key);
    harness.get_by_role_and_label(role, &label).focus();
    settle(harness);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_role_and_label(role, &label).type_text(text);
    settle(harness);
}

fn click(harness: &mut Harness<'_, KetchupApp>, key: &str) {
    let label = harness.state().catalog.text(key);
    harness.get_by_role_and_label(Role::Button, &label).click();
    settle(harness);
}

#[test]
fn rows_of_the_editor_are_a_pattern_only_with_a_name_of_its_own() {
    let made = own_hatch_pattern(" tile ", "45, 0,0, 0,2, 1,-0.5\n135, 0,0, 0,2").unwrap();
    assert_eq!(made.name, "TILE");
    assert_eq!(made.lines.len(), 2);
    assert_eq!(made.lines[0].dashes_mm, vec![1.0, -0.5]);
    assert!(matches!(
        own_hatch_pattern("ansi31", "45, 0,0, 0,2"),
        Err(OwnPatternError::BuiltIn)
    ));
    assert!(matches!(
        own_hatch_pattern("a;b", "45, 0,0, 0,2"),
        Err(OwnPatternError::Name)
    ));
    assert!(matches!(
        own_hatch_pattern("TILE", " "),
        Err(OwnPatternError::NoLines)
    ));
    // A bad number is told on its own row of the editor.
    let Err(OwnPatternError::Lines(reason)) =
        own_hatch_pattern("TILE", "45, 0,0, 0,2\n0, x,0, 0,1")
    else {
        panic!("a row with no number is no pattern");
    };
    assert!(reason.to_string().starts_with("line 2 "), "{reason}");
    // Lines on one another are no pattern.
    assert!(own_hatch_pattern("TILE", "45, 0,0, 0,0").is_err());
}

#[test]
fn a_pattern_made_on_the_hatch_card_is_kept_in_the_library_and_given_to_the_hatch() {
    let mut harness = shell_of(imported_alone_with(SQUARE));
    let hatch = pick_hatch(&mut harness);
    assert!(
        harness.state().window.styles.hatch_patterns.is_empty(),
        "no .PAT read"
    );
    let undo = harness.state().undo_step_count();

    // 45Â° lines 2 mm apart, dash 1 and gap 0,5, written only through the card.
    type_into(&mut harness, Role::TextInput, "hatch-editor-name", "dlazba");
    type_into(
        &mut harness,
        Role::TextInput,
        "hatch-editor-lines",
        "45, 0,0, 0,2, 1,-0.5",
    );
    click(&mut harness, "hatch-editor-save");
    let state = harness.state();
    let kept = (state.window.styles.hatch_patterns.iter())
        .find(|known| known.name == "DLAZBA")
        .cloned()
        .expect("kept in the library");
    assert_eq!(kept.lines[0].dashes_mm, vec![1.0, -0.5]);
    assert!((kept.lines[0].angle_deg - 45.0).abs() < 1e-9);
    assert_eq!(
        state.dock.hatch_draft.as_ref().unwrap().choice,
        HatchChoice::Pattern("DLAZBA".into())
    );
    assert_eq!(state.undo_step_count(), undo, "saving changes no drawing");

    click(&mut harness, "hatch-card-apply");
    let state = harness.state();
    assert_eq!(state.undo_step_count(), undo + 1, "{}", state.digest);
    let given = (state.document.current().underlays().next().unwrap())
        .edits
        .rehatched_objects
        .get(&hatch)
        .cloned()
        .expect("the hatch changed");
    assert_eq!(given.pattern_name(), "DLAZBA");
    assert!(!given.dashes().unwrap().is_empty(), "drawn in its dashes");

    // The chosen pattern is taken into the editor, changed to 3 mm apart and saved again:
    // the library keeps one DLAZBA, the changed one.
    click(&mut harness, "hatch-editor-edit");
    assert_eq!(
        harness.state().dock.hatch_draft.as_ref().unwrap().own.name,
        "DLAZBA"
    );
    type_into(
        &mut harness,
        Role::TextInput,
        "hatch-editor-lines",
        "45, 0,0, 0,3, 1,-0.5",
    );
    click(&mut harness, "hatch-editor-save");
    let library = &harness.state().window.styles.hatch_patterns;
    let kept: Vec<_> = library
        .iter()
        .filter(|known| known.name == "DLAZBA")
        .collect();
    assert_eq!(kept.len(), 1);
    assert_ne!(*kept[0], given_pattern(&given), "the changed one is kept");

    // A built-in pattern taken into the editor is saved only under a name of its own.
    harness
        .state_mut()
        .dock
        .hatch_draft
        .as_mut()
        .unwrap()
        .choice = HatchChoice::Pattern("ANSI31".into());
    settle(&mut harness);
    click(&mut harness, "hatch-editor-edit");
    let save = harness.state().catalog.text("hatch-editor-save");
    assert!(
        harness
            .get_by_role_and_label(Role::Button, &save)
            .accesskit_node()
            .is_disabled()
    );
}

fn given_pattern(
    given: &ketchup_model::underlay::rehatch::Hatch,
) -> ketchup_model::underlay::hatch_pattern::HatchPattern {
    given.pattern.clone().expect("a patterned hatch")
}
