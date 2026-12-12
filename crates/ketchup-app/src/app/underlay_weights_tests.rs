//! Lineweight of lines picked in a drawing, in a headless window (Peťo 2026-12-08, bod 6):
//! the right-click menu's Lineweight gives the line picked a weight of the list, one Undo
//! step, and it is drawn with it; a text picked with it keeps its own.
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, point, shell_of};
use crate::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

pub(super) fn right_click(harness: &mut Harness<'_, KetchupApp>, world: Vec3) {
    let screen = point(harness, world);
    // The menu opens on the response the pointer is over, which egui knows from a move.
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(screen));
    harness.step();
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: screen,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
    }
}

/// The weight, in hundredths of a millimetre, each polyline of object `id` of the only
/// drawing is drawn with.
fn drawn_weights(app: &KetchupApp, id: u32) -> Vec<u16> {
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let lines = app.cached_underlay_lines(underlay).unwrap();
    let object = &lines.objects().objects[usize::try_from(id).unwrap()];
    let mut weights = Vec::new();
    for part in &object.parts {
        let layer = &lines.layers()[usize::try_from(part.layer).unwrap()];
        let mut start = 0;
        for (end, style) in layer.polyline_ends().iter().zip(layer.polyline_styles()) {
            if start >= usize::try_from(part.points.start).unwrap()
                && *end <= usize::try_from(part.points.end).unwrap()
            {
                weights.push(lines.style(*style).weight_hmm);
            }
            start = *end;
        }
    }
    weights
}

/// Two lines at x 300 to 400, y 0 and 100.
const TWO_LINES: &str = "0\nLINE\n5\n40\n8\nwalls\n10\n300\n20\n0\n11\n400\n21\n0\n\
    0\nLINE\n5\n41\n8\nwalls\n10\n300\n20\n100\n11\n400\n21\n100\n";

#[test]
fn the_right_click_menu_gives_a_picked_line_a_lineweight_one_undo_step() {
    let mut harness = shell_of(imported_alone_with(TWO_LINES));
    let low = Vec3::new(350.0, 0.0, 0.0);
    let undo = harness.state().undo_step_count();

    click(&mut harness, low);
    settle(&mut harness);
    let picked: Vec<u32> = (harness.state().selection.underlay_objects().iter())
        .copied()
        .collect();
    assert_eq!(picked.len(), 1, "{}", harness.state().digest);
    let line = picked[0];
    let before = drawn_weights(harness.state(), line);

    right_click(&mut harness, low);
    settle(&mut harness);
    // A submenu's button reads its name with an arrow after it.
    harness.get_by_label("Lineweight \u{23F5}").click();
    settle(&mut harness);
    let half = harness.state().lineweight_label(50);
    harness.get_by_label(&half).click();
    settle(&mut harness);

    let state = harness.state();
    assert_eq!(state.undo_step_count(), undo + 1, "{}", state.digest);
    let snapshot = state.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    assert_eq!(underlay.edits.weighted_objects.get(&line), Some(&50));
    assert_eq!(drawn_weights(state, line), vec![50]);
    assert!(state.digest.contains(&half), "{}", state.digest);
    // Still picked, so another weight can be chosen at once.
    assert!(state.selection.underlay_objects().contains(&line));

    harness.state_mut().undo();
    settle(&mut harness);
    assert_eq!(drawn_weights(harness.state(), line), before);
}
