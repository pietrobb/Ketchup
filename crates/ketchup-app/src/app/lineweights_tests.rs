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
