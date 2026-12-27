//! Lineweights in a headless window (Peťo 2026-12-08, bod 6): shown by default, the LWT
//! (HRÚBKY) button of the status bar and the command turn them over.
use super::underlay_transform_tests::shell;
use crate::*;
use egui_kittest::kittest::Queryable;

#[test]
fn the_lineweights_button_turns_real_weights_off_and_on() {
    let mut harness = shell();
    assert!(harness.state().lineweights(), "shown by default");

    // Not at its place: the button moves as the exact progress beside it changes.
    harness.get_by_label("LWT").click_accesskit();
    harness.step();
    harness.step();
    let app = harness.state();
    assert!(!app.lineweights());
    assert_eq!(app.digest, app.catalog.text("digest-lineweights-off"));

    harness
        .state_mut()
        .dispatch_command(AppCommand::Lineweights);
    let app = harness.state();
    assert!(app.lineweights());
    assert_eq!(app.digest, app.catalog.text("digest-lineweights-on"));
}

/// A click whose release came after the facts beside it had changed missed the button.
#[test]
fn the_buttons_stay_put_when_the_facts_beside_them_change() {
    let mut harness = shell();
    let places = |harness: &egui_kittest::Harness<'static, KetchupApp>| {
        ["LWT", "ORTHO"].map(|name| harness.get_by_label(name).rect())
    };
    let before = places(&harness);
    let facts = harness.get_by_label_contains("grid").rect();
    harness
        .state_mut()
        .dispatch_command(AppCommand::View(ViewFlag::Grid));
    harness.run_steps(2);
    assert_ne!(harness.get_by_label_contains("grid").rect(), facts);
    assert_eq!(places(&harness), before);
}
