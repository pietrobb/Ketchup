//! A view dragged in the sheet preview, in a headless window, is placed where it is
//! dropped, and the document keeps the place for every later export (permit roadmap
//! WP-1.9).
use super::project_drawings_tests::add_box;
use crate::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ketchup_manufacturing::project_drawings::{Placement, ViewId, ViewPlace, ViewPlacing};

/// The first sheet with a view the set lays out: its index, the view and where it lies.
fn placeable(app: &KetchupApp) -> (usize, ViewId, ViewPlacing) {
    let set = app
        .drawings
        .preview
        .set
        .as_ref()
        .expect("the preview is made");
    set.sheets
        .iter()
        .enumerate()
        .find_map(|(index, sheet)| {
            let view = sheet.views.iter().find(|view| view.id.is_some())?;
            Some((index, view.id?, view.place?))
        })
        .expect("a sheet with a placed view")
}

/// Where view `id` lies in the set `app` exports now.
fn exported_place(app: &KetchupApp, id: ViewId) -> ViewPlacing {
    app.project_drawings()
        .unwrap()
        .sheets
        .iter()
        .flat_map(|sheet| &sheet.views)
        .find(|view| view.id == Some(id))
        .and_then(|view| view.place)
        .unwrap()
}

/// Presses the primary button at `from`, moves to `to` in steps and lets go there.
fn drag(harness: &mut Harness<'_, KetchupApp>, from: Pos2, to: Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(from));
    harness.step();
    harness.input_mut().events.push(button(from, true));
    harness.step();
    for step in 1..=4 {
        let at = from + (to - from) * (step as f32 / 4.0);
        harness
            .input_mut()
            .events
            .push(egui::Event::PointerMoved(at));
        harness.step();
    }
    harness.input_mut().events.push(button(to, false));
    harness.step();
}

#[test]
fn a_view_dragged_in_the_sheet_preview_is_placed_where_it_is_dropped_and_kept() {
    let mut app = KetchupApp::new();
    add_box(&mut app, 905, "house", 0.0);
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let mut harness = Harness::builder()
        .with_size(Vec2::new(1600.0, 1200.0))
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.step();
    let context = harness.ctx.clone();
    harness.state_mut().start_sheet_preview(&context);
    harness.state_mut().finish_sheet_preview(&context);
    let (sheet, id, laid) = placeable(harness.state());
    assert_eq!(laid.how, Placement::Rows, "nothing placed yet");
    harness.state_mut().drawings.preview.shown = sheet;
    harness.step();
    harness.step();

    let page = harness
        .state()
        .drawings
        .preview
        .page_rect
        .expect("the sheet painted in the preview");
    let size_mm = harness
        .state()
        .drawings
        .preview
        .set
        .as_ref()
        .unwrap()
        .sheets[sheet]
        .page
        .size_mm;
    let per_mm = page.width() / size_mm[0] as f32;
    let screen = |[x, y]: [f64; 2]| page.min + egui::vec2(x as f32, y as f32) * per_mm;
    let grab = screen([
        laid.at_mm[0] + laid.size_mm[0] / 2.0,
        laid.at_mm[1] + laid.size_mm[1] / 2.0,
    ]);
    let moved_mm = [30.0, 10.0];
    drag(
        &mut harness,
        grab,
        grab + egui::vec2(moved_mm[0], moved_mm[1]) * per_mm,
    );

    let wanted = [0, 1].map(|axis| laid.at_mm[axis] + f64::from(moved_mm[axis] as f32));
    let kept = harness.state().stored_sheet_settings().unwrap().view_places;
    assert_eq!(kept.len(), 1, "one place kept: {kept:?}");
    let ViewPlace { view, at_mm } = kept[0];
    assert_eq!(view, id);
    for axis in 0..2 {
        assert!(
            (f64::from(at_mm[axis]) - wanted[axis]).abs() <= 1.0,
            "dropped at {at_mm:?}, {moved_mm:?} mm from {:?}",
            laid.at_mm
        );
    }
    assert!(harness.state().drawings.unsaved, "the document changed");

    // The preview is drawn again with the view where it was dropped, and so is every
    // later export.
    harness.state_mut().finish_sheet_preview(&context);
    let (_, _, shown) = placeable(harness.state());
    let exported = exported_place(harness.state(), id);
    for place in [shown, exported] {
        assert_eq!(place.how, Placement::Placed, "{place:?}");
        assert_eq!(place.at_mm, at_mm.map(f64::from));
    }

    // Dropped off the sheet's left edge, the view stays in its row and the preview says
    // why.
    harness.step();
    let grab = screen([
        shown.at_mm[0] + shown.size_mm[0] / 2.0,
        shown.at_mm[1] + shown.size_mm[1] / 2.0,
    ]);
    let off = (shown.at_mm[0] + 5.0) as f32;
    drag(&mut harness, grab, grab - egui::vec2(off, 0.0) * per_mm);
    harness.state_mut().finish_sheet_preview(&context);
    let (_, _, refused) = placeable(harness.state());
    assert_eq!(refused.how, Placement::OffDrawingArea, "{refused:?}");
    assert_eq!(refused.at_mm, laid.at_mm, "back in its row");
    harness.step();
    assert!(
        harness
            .query_by_label_contains("runs off the drawing area")
            .is_some(),
        "the preview says why the view stays in its row"
    );
}
