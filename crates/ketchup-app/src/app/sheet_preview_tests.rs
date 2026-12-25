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

fn button(pos: Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

/// Presses the primary button at `from`, moves to `to` in steps and lets go there.
fn drag(harness: &mut Harness<'_, KetchupApp>, from: Pos2, to: Pos2) {
    hold(harness, from, to);
    harness.input_mut().events.push(button(to, false));
    harness.step();
}

/// Presses the primary button at `from` and moves to `to` in steps, the button held.
fn hold(harness: &mut Harness<'_, KetchupApp>, from: Pos2, to: Pos2) {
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
}

/// A box's drawing set previewed in a headless window, at its first sheet with a view the
/// set lays out: that sheet, the view and where it lies.
fn previewed() -> (Harness<'static, KetchupApp>, usize, ViewId, ViewPlacing) {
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
    (harness, sheet, id, laid)
}

/// Where the shown sheet is painted, and at how many points to the millimetre.
fn page_of(app: &KetchupApp) -> (Rect, f32) {
    let preview = &app.drawings.preview;
    let page = preview.page_rect.expect("the sheet painted in the preview");
    let size_mm = preview.set.as_ref().unwrap().sheets[preview.shown]
        .page
        .size_mm;
    (page, page.width() / size_mm[0] as f32)
}

#[test]
fn a_view_dragged_in_the_sheet_preview_is_placed_where_it_is_dropped_and_kept() {
    let (mut harness, _, id, laid) = previewed();
    let context = harness.ctx.clone();
    let (page, per_mm) = page_of(harness.state());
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

    let wanted = [0, 1].map(|axis| laid.at_mm[axis] + f64::from(moved_mm[axis]));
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

/// Presses the middle of the shown view and takes it `by_mm` of the page away.
fn take_view(harness: &mut Harness<'_, KetchupApp>, by_mm: [f32; 2], drop: bool) {
    let (_, _, place) = placeable(harness.state());
    let (page, per_mm) = page_of(harness.state());
    let middle = [0, 1].map(|axis| (place.at_mm[axis] + place.size_mm[axis] / 2.0) as f32);
    let grab = page.min + egui::vec2(middle[0], middle[1]) * per_mm;
    let to = grab + egui::vec2(by_mm[0], by_mm[1]) * per_mm;
    if drop {
        drag(harness, grab, to);
    } else {
        hold(harness, grab, to);
    }
}

/// The places kept, once the preview is drawn with them.
fn kept(harness: &mut Harness<'_, KetchupApp>) -> Vec<ViewPlace> {
    let context = harness.ctx.clone();
    harness.state_mut().finish_sheet_preview(&context);
    harness.step();
    (harness.state().stored_sheet_settings().unwrap()).view_places
}

fn with_command(harness: &mut Harness<'_, KetchupApp>, key: egui::Key) {
    harness.key_press_modifiers(egui::Modifiers::COMMAND, key);
    harness.step();
}

/// R1223og-AN-8: Ctrl+Z after a view was dragged in the preview undid the last step of the
/// model, and nothing took the view back. What came last goes first, view or step.
#[test]
fn undo_takes_back_the_place_of_a_view_before_the_step_of_the_model_before_it() {
    let (mut harness, _, id, laid) = previewed();
    let steps = harness.state().undo_step_count();
    let model = harness.state().canonical_digest();
    take_view(&mut harness, [30.0, 10.0], true);
    let placed = kept(&mut harness);
    assert_eq!(placed.len(), 1, "{placed:?}");

    with_command(&mut harness, egui::Key::Z);
    assert_eq!(kept(&mut harness), []);
    let app = harness.state();
    assert_eq!(app.digest, app.catalog.text("digest-view-place-undone"));
    assert_eq!(app.canonical_digest(), model, "the model stays");
    assert_eq!(app.undo_step_count(), steps);
    assert_eq!(placeable(app).2, laid, "drawn in its row again");
    with_command(&mut harness, egui::Key::Y);
    assert_eq!(kept(&mut harness), placed);
    let app = harness.state();
    assert_eq!(app.digest, app.catalog.text("digest-view-place-redone"));
    assert_eq!(exported_place(app, id).how, Placement::Placed);

    // A step of the model after it is undone first, then the place, then the box.
    add_box(harness.state_mut(), 907, "shed", 9000.0);
    let shed = harness.state().canonical_digest();
    with_command(&mut harness, egui::Key::Z);
    assert_eq!(harness.state().canonical_digest(), model);
    assert_eq!(kept(&mut harness), placed);
    with_command(&mut harness, egui::Key::Z);
    assert_eq!(kept(&mut harness), []);
    assert_eq!(harness.state().canonical_digest(), model);
    with_command(&mut harness, egui::Key::Y);
    assert_eq!(kept(&mut harness), placed);
    assert_eq!(harness.state().canonical_digest(), model);
    with_command(&mut harness, egui::Key::Y);
    assert_eq!(harness.state().canonical_digest(), shed);

    // Taken back and another step made, it is not placed again, as an undone step is not.
    with_command(&mut harness, egui::Key::Z);
    with_command(&mut harness, egui::Key::Z);
    assert_eq!(kept(&mut harness), []);
    add_box(harness.state_mut(), 909, "barn", 9000.0);
    let app = harness.state();
    assert!(!app.command_is_enabled(AppCommand::Redo));
    with_command(&mut harness, egui::Key::Z);
    with_command(&mut harness, egui::Key::Y);
    assert_eq!(kept(&mut harness), []);
}

/// Esc while a view is dragged left it to be placed when let go, and dropped the selection.
#[test]
fn escape_while_a_view_is_dragged_leaves_it_where_it_was_and_keeps_the_selection() {
    let (mut harness, ..) = previewed();
    let app = harness.state_mut();
    app.select_all();
    let selected = app.selected_occurrence_ids();
    assert!(!selected.is_empty());
    take_view(&mut harness, [30.0, 10.0], false);
    harness.key_press(egui::Key::Escape);
    harness.step();
    let app = harness.state();
    assert_eq!(app.digest, app.catalog.text("digest-cancelled"));
    let let_go = harness.ctx.input(|input| input.pointer.latest_pos());
    (harness.input_mut().events).push(button(let_go.unwrap(), false));
    harness.step();
    assert_eq!(kept(&mut harness), []);
    assert_eq!(harness.state().selected_occurrence_ids(), selected);
}

/// A view with a place of its own is laid out with the others again by its button, which
/// Undo takes back.
#[test]
fn a_placed_view_is_laid_out_automatically_again_by_its_button() {
    let (mut harness, sheet, id, laid) = previewed();
    let button = |app: &KetchupApp| {
        let set = app.drawings.preview.set.as_ref().unwrap();
        let view = set.sheets[sheet].views.iter().find(|v| v.id == Some(id));
        app.catalog.format(
            "drawings-preview-place-automatically",
            &BTreeMap::from([("view", view.unwrap().title.clone())]),
        )
    };
    let label = button(harness.state());
    assert!(harness.query_by_label(&label).is_none(), "nothing placed");
    take_view(&mut harness, [30.0, 10.0], true);
    let placed = kept(&mut harness);
    harness.get_by_label(&label).click();
    harness.step();
    harness.step();
    assert_eq!(kept(&mut harness), []);
    assert_eq!(placeable(harness.state()).2, laid);
    with_command(&mut harness, egui::Key::Z);
    assert_eq!(kept(&mut harness), placed);
}

/// An export that keeps other places changes only the views it names: a view placed
/// elsewhere since is passed over, and Undo and Redo still reach the one placed before it.
#[test]
fn undo_reaches_a_place_given_before_one_an_export_changed() {
    let mut app = KetchupApp::new();
    let place = |view, at_mm| Some(ViewPlace { view, at_mm });
    let kept = |app: &KetchupApp| {
        let mut places = app.stored_sheet_settings().unwrap().view_places;
        places.sort_by_key(|place| place.at_mm);
        places
    };
    let [front, back] = [ViewId::Front, ViewId::Back];
    let steps = app.undo_step_count();
    app.place_sheet_view(front, place(front, [10, 10])).unwrap();
    app.place_sheet_view(back, place(back, [20, 20])).unwrap();
    let mut settings = app.stored_sheet_settings().unwrap();
    settings.view_places = vec![
        place(front, [10, 10]).unwrap(),
        place(back, [30, 30]).unwrap(),
    ];
    app.store_sheet_settings(settings);

    assert!(app.command_is_enabled(AppCommand::Undo));
    app.dispatch_command(AppCommand::Undo);
    assert_eq!(kept(&app), [place(back, [30, 30]).unwrap()]);
    assert_eq!(app.undo_step_count(), steps, "no step of the model");
    app.dispatch_command(AppCommand::Redo);
    assert_eq!(kept(&app).len(), 2);
    assert_eq!(kept(&app)[0], place(front, [10, 10]).unwrap());
}
