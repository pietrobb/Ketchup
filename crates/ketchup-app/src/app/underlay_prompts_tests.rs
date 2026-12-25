//! What the tools of a drawing ask for, in a headless window: the hint card says the step
//! the tool waits for (R1223og-UL-11), and Offset says at the first click what it cannot
//! take (R1223og-UL-8).
use super::underlay_edit::FindRegions;
use super::underlay_snapping_tests::{imported_alone_with, imported_with};
use super::underlay_transform_tests::{click, press, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::underlay::drawn::DrawnShape;

/// Apart from the next click, so the two are not taken for a double click.
fn click_apart(harness: &mut Harness<'_, KetchupApp>, at: [f64; 2]) {
    click(harness, Vec3::new(at[0], at[1], 0.0));
    for _ in 0..40 {
        harness.step();
    }
}

fn hint_is(harness: &Harness<'_, KetchupApp>, key: &str) {
    let app = harness.state();
    assert_eq!(app.tool_hint(), app.catalog.text(key));
}

#[test]
fn mirror_asks_for_its_line_with_a_drawing_picked_and_for_a_face_with_a_part() {
    let mut harness = shell_of(imported_with(""));
    click_apart(&mut harness, [240.0, 120.0]);
    assert!(harness.state().picked_underlay_objects().is_some());
    harness.state_mut().dispatch_command(AppCommand::Mirror);
    hint_is(&harness, "status-underlay-mirror-first");
    click_apart(&mut harness, [260.0, 0.0]);
    hint_is(&harness, "status-underlay-mirror-second");

    press(&mut harness, egui::Key::Escape);
    press(&mut harness, egui::Key::Escape);
    let app = harness.state_mut();
    assert_eq!(app.active_tool, ActiveTool::Select);
    app.selection.clear();
    app.select_from_outliner(InstancePath::root(OccurrenceId(1)), false);
    app.dispatch_command(AppCommand::Mirror);
    hint_is(&harness, "hint-mirror");
}

#[test]
fn the_dimension_tool_asks_for_its_three_points_in_order() {
    let mut harness = shell_of(imported_alone_with(""));
    click_apart(&mut harness, [140.0, 20.0]);
    harness
        .state_mut()
        .dispatch_command(AppCommand::DimensionIntoUnderlay);
    hint_is(&harness, "status-underlay-dimension-first");
    click_apart(&mut harness, [40.0, 20.0]);
    hint_is(&harness, "status-underlay-dimension-second");
    click_apart(&mut harness, [240.0, 20.0]);
    hint_is(&harness, "status-underlay-dimension-line");

    // A tool taken up after it says what it is for, not what the last one waited for.
    harness.state_mut().dispatch_command(AppCommand::Move);
    hint_is(&harness, "hint-move");
}

/// Offset takes one straight line: a circle, a text and a rectangle are refused at the
/// click on them, and the next click may take a line.
#[test]
fn offset_refuses_what_is_no_line_at_the_first_click() {
    let mut harness = shell_of(imported_alone_with(""));
    let id = (harness.state().document.current().underlays())
        .next()
        .unwrap()
        .id;
    let shapes = vec![
        DrawnShape::Circle {
            center_mm: [140.0, 70.0],
            radius_mm: 20.0,
        },
        DrawnShape::Polyline {
            points_mm: vec![[80.0, 200.0], [160.0, 200.0], [160.0, 260.0], [80.0, 260.0]],
            closed: true,
        },
    ];
    let app = harness.state_mut();
    app.draw_into_underlay(id, "axes", shapes, FindRegions::Here)
        .unwrap();
    app.dispatch_command(AppCommand::OffsetUnderlayLine);
    let undo = harness.state().undo_step_count();
    for at in [[160.0, 70.0], [120.0, 200.0]] {
        click_apart(&mut harness, at);
        let app = harness.state();
        assert_eq!(app.gesture.underlay_offset, None, "{at:?} is kept");
        assert_eq!(app.status_key, "status-underlay-offset-line");
        assert_eq!(
            app.digest,
            app.catalog.text("digest-underlay-offset-not-a-line"),
            "{at:?}"
        );
        assert_eq!(app.undo_step_count(), undo);
    }
    click_apart(&mut harness, [140.0, 20.0]);
    hint_is(&harness, "status-underlay-offset-side");
    // Enter after the distance asks for the side, and says when the distance is none.
    for (typed, says) in [
        ("abc", "digest-sketch-invalid-length"),
        ("-20", "digest-sketch-invalid-length"),
        ("20", "status-underlay-offset-side"),
    ] {
        let app = harness.state_mut();
        app.value_box.input = typed.to_owned();
        assert!(!app.apply_value_input());
        assert_eq!(app.digest, app.catalog.text(says), "{typed}");
    }
    click_apart(&mut harness, [100.0, 0.0]);
    assert_eq!(harness.state().undo_step_count(), undo + 1);
    // A turn of the picked line has no centre until it is clicked.
    let app = harness.state_mut();
    app.dispatch_command(AppCommand::Rotate);
    for (typed, says) in [
        ("0", "digest-rotate-invalid-angle"),
        ("90", "digest-nothing-to-apply"),
    ] {
        app.value_box.input = typed.to_owned();
        assert!(!app.apply_value_input());
        assert_eq!(app.digest, app.catalog.text(says), "{typed}");
    }
}
