//! The brush in a headless window (Peťo 2026-12-08, bod 16): Match properties takes the
//! picked line as the source; a line clicked and one caught by a window take its layer,
//! color and lineweight, one Undo step each, without being picked; a right click ends it.
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, point, press, shell_of};
use super::underlay_window_tests::drag;
use crate::*;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use ketchup_model::underlay::colors::ObjectColor;

/// Lines at x 300 to 400: on walls at y 0 and 200, on doors at y 100.
const THREE_LINES: &str = "0\nLINE\n5\n40\n8\nwalls\n10\n300\n20\n0\n11\n400\n21\n0\n\
    0\nLINE\n5\n41\n8\ndoors\n10\n300\n20\n100\n11\n400\n21\n100\n\
    0\nLINE\n5\n42\n8\nwalls\n10\n300\n20\n200\n11\n400\n21\n200\n";

fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

fn right_click(harness: &mut Harness<'_, KetchupApp>, world: Vec3) {
    let screen = point(harness, world);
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

fn id_of(app: &KetchupApp, handle: u64) -> u32 {
    let snapshot = app.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let lines = app.cached_underlay_lines(underlay).unwrap();
    let index = (lines.objects().objects.iter())
        .position(|object| object.parent.is_none() && object.handle == handle)
        .unwrap();
    u32::try_from(index).unwrap()
}

/// The layer, color and lineweight given to object `id` in Kečup.
fn given(app: &KetchupApp, id: u32) -> (Option<String>, Option<ObjectColor>, Option<i16>) {
    let snapshot = app.document.current();
    let edits = &snapshot.underlays().next().unwrap().edits;
    (
        edits.layered_objects.get(&id).cloned(),
        edits.colored_objects.get(&id).copied(),
        edits.weighted_objects.get(&id).copied(),
    )
}

#[test]
fn the_brush_gives_clicked_and_windowed_lines_the_source_s_properties() {
    let mut harness = shell_of(imported_alone_with(THREE_LINES));
    let [low, door, high] = [0x40, 0x41, 0x42].map(|handle| id_of(harness.state(), handle));
    click(&mut harness, Vec3::new(350.0, 100.0, 0.0));
    settle(&mut harness);
    let picked = |harness: &Harness<'_, KetchupApp>| {
        (harness.state().selection.underlay_objects().iter())
            .copied()
            .collect::<Vec<_>>()
    };
    assert_eq!(picked(&harness), [door], "{}", harness.state().digest);
    assert!(
        harness
            .state_mut()
            .color_picked_underlay_objects(ObjectColor::Index(1))
    );
    assert!(harness.state_mut().weigh_picked_underlay_objects(50));
    settle(&mut harness);

    right_click(&mut harness, Vec3::new(350.0, 100.0, 0.0));
    settle(&mut harness);
    harness.get_by_label("Match properties (brush)").click();
    settle(&mut harness);
    assert!(
        harness.state().digest.starts_with("Brush"),
        "{}",
        harness.state().digest
    );
    let undo = harness.state().undo_step_count();
    let doors = (
        Some("doors".to_owned()),
        Some(ObjectColor::Index(1)),
        Some(50),
    );

    click(&mut harness, Vec3::new(350.0, 0.0, 0.0));
    settle(&mut harness);
    let state = harness.state();
    assert_eq!(state.undo_step_count(), undo + 1, "{}", state.digest);
    assert_eq!(given(state, low), doors);
    assert_eq!(picked(&harness), [door], "the line clicked is not picked");

    drag(
        &mut harness,
        Vec3::new(290.0, 190.0, 0.0),
        Vec3::new(410.0, 210.0, 0.0),
        false,
    );
    settle(&mut harness);
    let state = harness.state();
    assert_eq!(state.undo_step_count(), undo + 2, "{}", state.digest);
    assert_eq!(given(state, high), doors);

    // A right click puts the brush away; a click picks again.
    right_click(&mut harness, Vec3::new(350.0, 150.0, 0.0));
    settle(&mut harness);
    press(&mut harness, egui::Key::Escape);
    settle(&mut harness);
    assert_eq!(harness.state().selection.underlay_brush(), None);
    click(&mut harness, Vec3::new(350.0, 0.0, 0.0));
    settle(&mut harness);
    assert_eq!(picked(&harness), [low]);
    assert_eq!(harness.state().undo_step_count(), undo + 2);

    harness.state_mut().undo();
    settle(&mut harness);
    assert_eq!(given(harness.state(), high), (None, None, None));
    assert_eq!(given(harness.state(), low), doors);
}

/// The whole tool rail — the hand, the brush under it and Delete — stays on screen in a
/// maximized window of a 1920×1080 laptop at 125 % and 150 % scaling, not only in a tall
/// one, and the brush button there still starts the brush.
#[test]
fn the_hand_the_brush_and_delete_stay_on_screen_in_a_laptop_window() {
    for size in [Vec2::new(1536.0, 800.0), Vec2::new(1280.0, 650.0)] {
        let mut harness = Harness::builder()
            .with_size(size)
            .with_step_dt(1.0 / 60.0)
            .build_state(
                |context, app: &mut KetchupApp| app.ui(context),
                imported_alone_with(THREE_LINES),
            );
        settle(&mut harness);
        let rail_bottom = size.y - 32.0;
        for key in ["tool-orbit", "tool-pan", "tool-match-properties"] {
            let name = harness.state().catalog.text(key);
            let rect = harness.get_by_label(&name).rect();
            assert!(
                rect.top() >= 78.0 && rect.bottom() <= rail_bottom,
                "{key} at {size:?} is off the rail: {rect:?}"
            );
        }
        let delete = harness.state().command_label(AppCommand::Delete);
        let rect = harness.get_by_label(&delete).rect();
        assert!(rect.bottom() <= rail_bottom, "Delete at {size:?}: {rect:?}");
        let [hand, brush] = ["tool-pan", "tool-match-properties"].map(|key| {
            harness
                .get_by_label(&harness.state().catalog.text(key))
                .rect()
        });
        assert!(brush.top() >= hand.bottom() && brush.top() - hand.bottom() < hand.height());

        let label = harness.state().catalog.text("tool-match-properties");
        harness.get_by_label(&label).click();
        settle(&mut harness);
        assert!(
            harness.state().gesture.brush_awaits_source,
            "{size:?}: {}",
            harness.state().digest
        );
    }
}

/// Peťo #16414 k44413: the brush has its own button in the tool rail right under the
/// hand (Pan). Pressed with nothing picked, it asks for the source: the line clicked
/// next becomes it, a click on a line brushes it, and the button pressed again puts the
/// brush away; Esc or a right click cancels the wait for the source.
#[test]
fn the_brush_button_in_the_tool_rail_starts_and_ends_the_brush() {
    let mut harness = shell_of(imported_alone_with(THREE_LINES));
    let [low, door] = [0x40, 0x41].map(|handle| id_of(harness.state(), handle));
    let label = harness.state().catalog.text("tool-match-properties");
    settle(&mut harness);
    let hand = harness.state().catalog.text("tool-pan");
    let [hand, brush] = [&hand, &label].map(|name| harness.get_by_label(name).rect());
    assert!(
        brush.top() >= hand.bottom() && brush.top() - hand.bottom() < hand.height(),
        "the brush sits right under the hand: hand {hand:?}, brush {brush:?}"
    );
    assert!((brush.center().x - hand.center().x).abs() < 1.0);

    // The door line gets a lineweight, then nothing is picked.
    click(&mut harness, Vec3::new(350.0, 100.0, 0.0));
    settle(&mut harness);
    assert!(harness.state_mut().weigh_picked_underlay_objects(50));
    settle(&mut harness);
    press(&mut harness, egui::Key::Escape);
    settle(&mut harness);
    assert!(harness.state().picked_underlay_objects().is_none());
    assert!(harness.state().command_enabled(AppCommand::MatchProperties));
    assert!(!harness.get_by_label(&label).accesskit_node().is_disabled());

    // Esc and a right click cancel the wait for the source; a click picks again.
    harness.get_by_label(&label).click();
    settle(&mut harness);
    press(&mut harness, egui::Key::Escape);
    settle(&mut harness);
    harness.get_by_label(&label).click();
    settle(&mut harness);
    right_click(&mut harness, Vec3::new(350.0, 150.0, 0.0));
    settle(&mut harness);
    press(&mut harness, egui::Key::Escape);
    settle(&mut harness);
    assert!(!harness.state().gesture.brush_awaits_source);
    let undo = harness.state().undo_step_count();
    click(&mut harness, Vec3::new(350.0, 0.0, 0.0));
    settle(&mut harness);
    assert_eq!(given(harness.state(), low), (None, None, None));
    assert_eq!(harness.state().undo_step_count(), undo);
    press(&mut harness, egui::Key::Escape);
    settle(&mut harness);

    harness.get_by_label(&label).click();
    settle(&mut harness);
    assert_eq!(
        harness.state().digest,
        harness.state().catalog.text("digest-brush-pick-source")
    );
    click(&mut harness, Vec3::new(350.0, 100.0, 0.0));
    settle(&mut harness);
    let state = harness.state();
    assert_eq!(
        state.selection.underlay_brush(),
        Some(door),
        "{}",
        state.digest
    );
    assert_eq!(
        state.undo_step_count(),
        undo,
        "taking the source changes nothing"
    );

    click(&mut harness, Vec3::new(350.0, 0.0, 0.0));
    settle(&mut harness);
    let state = harness.state();
    assert_eq!(given(state, low).2, Some(50), "{}", state.digest);
    assert_eq!(state.undo_step_count(), undo + 1);

    harness.get_by_label(&label).click();
    settle(&mut harness);
    assert_eq!(harness.state().selection.underlay_brush(), None);
}
