//! File > Print window to PDF in a headless window (Peťo 2026-12-08, bod 14): two clicks
//! mark the window, the dialog takes the scale, and Save PDF writes one A4 sheet on which
//! the 200 mm wall is 40 mm at 1:5 and lies 20 mm below the axis 100 mm above it; a
//! window larger than the paper is refused with its size, and Esc drops the first corner.
use super::print_window::PendingPrintWindow;
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, press, shell_of};
use crate::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ketchup_model::sheet_pdf::Mark;

/// Apart from the next press, so the two are not taken for a double click.
fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

fn click_apart(harness: &mut Harness<'_, KetchupApp>, at: Vec3) {
    click(harness, at);
    settle(harness);
}

/// The Print window tool taken up and the window from (0, -20) to (300, 200) marked.
fn mark_window(harness: &mut Harness<'_, KetchupApp>) {
    harness
        .state_mut()
        .dispatch_command(AppCommand::PrintWindowToPdf);
    let app = harness.state();
    assert_eq!(app.active_tool, ActiveTool::PrintWindow, "{}", app.digest);
    click_apart(harness, Vec3::new(0.0, -20.0, 0.0));
    assert!(harness.state().modal.get::<PendingPrintWindow>().is_none());
    click_apart(harness, Vec3::new(300.0, 200.0, 0.0));
}

fn set_scale(harness: &mut Harness<'_, KetchupApp>, scale: &str) {
    if let Some(pending) = harness.state_mut().modal.get_mut::<PendingPrintWindow>() {
        pending.scale = scale.to_owned();
    }
    settle(harness);
}

#[test]
fn two_clicks_and_a_scale_print_the_window_to_one_pdf_sheet_at_the_scale() {
    let folder = tempfile::tempdir().unwrap();
    let pdf = folder.path().join("plan.pdf");
    let app = imported_alone_with("").with_dialogs(Box::new(
        dialogs::ScriptedFileDialogs::new().queue_export(&pdf),
    ));
    let mut harness = shell_of(app);
    let undo = harness.state().undo_step_count();
    mark_window(&mut harness);
    let app = harness.state();
    assert_eq!(app.active_tool, ActiveTool::Select);
    let pending = app
        .modal
        .get::<PendingPrintWindow>()
        .expect("the second click opens the dialog")
        .clone();
    // Wider than tall: across, and at the default 1:50 the window fits A4.
    assert_eq!((pending.format, pending.landscape), (0, true));

    set_scale(&mut harness, "5");
    let pending = harness
        .state()
        .modal
        .get::<PendingPrintWindow>()
        .unwrap()
        .clone();
    let window = pending.window().expect("A4 across at 1:5");
    assert_eq!(window.paper_mm, [297.0, 210.0]);
    let page = harness.state().print_window_page(&window).unwrap();
    // Every line of the drawing lies inside: the wall (40, 20)-(240, 20), joined with the
    // arc at its end, and the axis (40, 120)-(240, 120) are 200 / 5 = 40 mm long and
    // 100 / 5 = 20 mm apart.
    let horizontal = page
        .marks
        .iter()
        .filter_map(|mark| match mark {
            Mark::Line { points, .. } => Some(points.windows(2).map(|pair| (pair[0], pair[1]))),
            _ => None,
        })
        .flatten()
        .filter(|(a, b)| (a[1] - b[1]).abs() < 1e-9 && ((b[0] - a[0]).abs() - 40.0).abs() < 1e-9)
        .collect::<Vec<_>>();
    assert_eq!(horizontal.len(), 2, "{:?}", page.marks);
    assert!(
        ((horizontal[0].0[1] - horizontal[1].0[1]).abs() - 20.0).abs() < 1e-9,
        "{horizontal:?}"
    );

    harness.get_by_label("Save PDF…").click();
    settle(&mut harness);
    let app = harness.state();
    assert!(
        app.modal.get::<PendingPrintWindow>().is_none(),
        "{}",
        app.digest
    );
    assert!(app.digest.contains("1 : 5"), "{}", app.digest);
    assert_eq!(app.undo_step_count(), undo, "printing changes nothing");
    let bytes = std::fs::read(&pdf).expect("the PDF is written");
    assert!(bytes.starts_with(b"%PDF-1.7"));
    let text = String::from_utf8_lossy(&bytes);
    // A4 across in points.
    assert!(text.contains("/MediaBox [0 0 841.89 595.276]"));
}

#[test]
fn a_window_larger_than_the_paper_is_refused_and_esc_drops_the_first_corner() {
    let mut harness = shell_of(imported_alone_with(""));
    mark_window(&mut harness);
    // At 1:1 the window is about 300 × 220 mm, wider than A4 across.
    set_scale(&mut harness, "1");
    harness.get_by_label("Save PDF…").click();
    settle(&mut harness);
    let app = harness.state();
    assert!(
        app.digest.contains("larger than the paper"),
        "{}",
        app.digest
    );
    assert!(
        app.modal.get::<PendingPrintWindow>().is_some(),
        "the dialog stays open for another choice"
    );
    harness.get_by_label("Cancel").click();
    settle(&mut harness);
    assert!(harness.state().modal.get::<PendingPrintWindow>().is_none());

    harness
        .state_mut()
        .dispatch_command(AppCommand::PrintWindowToPdf);
    click_apart(&mut harness, Vec3::new(0.0, -20.0, 0.0));
    assert!(harness.state().gesture.print_window_from.is_some());
    press(&mut harness, egui::Key::Escape);
    let app = harness.state();
    assert!(app.gesture.print_window_from.is_none());
    assert_eq!(app.active_tool, ActiveTool::Select);
}
