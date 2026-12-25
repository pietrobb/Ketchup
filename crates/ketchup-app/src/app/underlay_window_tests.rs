//! A selection window dragged over a drawing in a headless window picks its objects as a
//! 2D CAD does (Peťo 2026-12-08, bod 4): drawn left to right it picks those it holds
//! whole, drawn right to left also those it touches, and with Shift it adds to the
//! selection without removing objects already picked.
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{point, shell_of};
use crate::*;
use egui_kittest::Harness;

/// A room label, and a solid hatch with no boundary object, beside the plan's lines.
const LABEL_AND_FLOOR: &str = concat!(
    "0\nTEXT\n8\nlabels\n10\n120\n20\n60\n40\n10\n1\n1.02 WC\n",
    "0\nHATCH\n8\nfloor\n10\n0\n20\n0\n30\n0\n2\nSOLID\n70\n1\n71\n0\n91\n1\n92\n3\n",
    "72\n0\n73\n1\n93\n4\n10\n100\n20\n180\n10\n180\n20\n180\n10\n180\n20\n240\n",
    "10\n100\n20\n240\n97\n0\n75\n0\n76\n1\n98\n0\n",
);

pub(super) fn drag(harness: &mut Harness<'_, KetchupApp>, from: Vec3, to: Vec3, shift: bool) {
    let modifiers = if shift {
        egui::Modifiers::SHIFT
    } else {
        egui::Modifiers::NONE
    };
    let start = point(harness, from);
    let end = harness.state().viewport_position(to).unwrap() + Vec2::new(2.0, 1.0);
    harness.input_mut().modifiers = modifiers;
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    };
    harness.input_mut().events.push(button(start, true));
    harness.step();
    for step in 1..=4 {
        let at = start + (end - start) * (step as f32 / 4.0);
        harness
            .input_mut()
            .events
            .push(egui::Event::PointerMoved(at));
        harness.step();
    }
    harness.input_mut().events.push(button(end, false));
    harness.step();
    harness.input_mut().modifiers = egui::Modifiers::NONE;
    // Apart from the next press, so the two are not taken for a double click.
    for _ in 0..40 {
        harness.step();
    }
}

fn picked(harness: &Harness<'_, KetchupApp>) -> usize {
    harness.state().selection.underlay_objects().len()
}

#[test]
fn a_selection_window_picks_objects_of_a_drawing_inside_or_touched() {
    let mut harness = shell_of(imported_alone_with(LABEL_AND_FLOOR));
    let id = harness
        .state()
        .document
        .current()
        .underlays()
        .next()
        .unwrap()
        .id;
    let digest = harness.state().canonical_digest();
    let (low, high) = (Vec3::new(20.0, -20.0, 0.0), Vec3::new(250.0, 135.0, 0.0));

    // Left to right: the wall line, the axes line above it and the label lie inside; the
    // arc runs out to x = 290, the cross axis down to y = 0 and up to 150, the floor
    // hatch lies above.
    drag(&mut harness, low, high, false);
    assert_eq!(harness.state().selected_underlay(), Some(id));
    assert_eq!(picked(&harness), 3, "{}", harness.state().digest);

    // Right to left: the arc and the cross axis it touches too.
    drag(&mut harness, high, low, false);
    assert_eq!(picked(&harness), 5, "{}", harness.state().digest);

    // Inside the hatch, right to left: the hatch it lies in; left to right: nothing, and
    // the picks are dropped.
    let (in_low, in_high) = (Vec3::new(130.0, 200.0, 0.0), Vec3::new(150.0, 220.0, 0.0));
    drag(&mut harness, in_high, in_low, false);
    assert_eq!(picked(&harness), 1, "{}", harness.state().digest);
    let app = harness.state();
    assert!(app.digest.contains("HATCH"), "{}", app.digest);
    drag(&mut harness, in_low, in_high, false);
    assert_eq!(picked(&harness), 0, "{}", harness.state().digest);

    // Shift adds: the three inside, then the whole hatch.
    drag(&mut harness, low, high, false);
    drag(
        &mut harness,
        Vec3::new(90.0, 170.0, 0.0),
        Vec3::new(190.0, 250.0, 0.0),
        true,
    );
    assert_eq!(picked(&harness), 4, "{}", harness.state().digest);

    // Repeat a window, then cross both new and already picked objects.
    let previous = harness.state().selection.underlay_objects().clone();
    drag(&mut harness, low, high, true);
    assert_eq!(harness.state().selection.underlay_objects(), &previous);
    drag(&mut harness, high, low, true);
    assert_eq!(picked(&harness), 6, "{}", harness.state().digest);
    drag(&mut harness, high, low, true);
    assert_eq!(picked(&harness), 6, "{}", harness.state().digest);
    assert_eq!(
        harness.state().canonical_digest(),
        digest,
        "picking changes nothing"
    );

    // Delete takes the original four out in one Undo step.
    drag(&mut harness, low, high, false);
    drag(
        &mut harness,
        Vec3::new(90.0, 170.0, 0.0),
        Vec3::new(190.0, 250.0, 0.0),
        true,
    );
    assert_eq!(harness.state().selection.underlay_objects(), &previous);
    let undo = harness.state().undo_step_count();
    harness.key_press(egui::Key::Delete);
    harness.step();
    assert_eq!(harness.state().undo_step_count(), undo + 1);
    drag(&mut harness, high, low, false);
    assert_eq!(picked(&harness), 2, "the arc and the cross axis are left");
}

/// A window over a drawing and a part takes the part, unless one draws into the drawing,
/// and says what it left out (R1223og-SE-7).
#[test]
fn a_window_takes_parts_before_the_drawing_they_stand_on() {
    use super::underlay_snapping_tests::imported;
    let mut harness = shell_of(imported());
    let part = harness
        .state()
        .document
        .current()
        .occurrences()
        .next()
        .map(Occurrence::id);
    let part = BTreeSet::from([InstancePath::root(part.unwrap())]);
    let (low, high) = (Vec3::new(-20.0, -20.0, 0.0), Vec3::new(300.0, 160.0, 0.0));
    let left_out = |harness: &Harness<'_, KetchupApp>, key: &str, count: usize| {
        let app = harness.state();
        let said = app
            .catalog
            .format(key, &BTreeMap::from([("count", count.to_string())]));
        assert!(app.digest.ends_with(&said), "{} / {said}", app.digest);
    };

    drag(&mut harness, high, low, false);
    assert_eq!(harness.state().selection.occurrences, part);
    assert_eq!(harness.state().selected_underlay(), None);
    let snapshot = harness.state().document.current();
    assert_eq!(snapshot.underlays().count(), 1);
    let rect = harness.state().camera.viewport_rect.unwrap();
    let app = harness.state();
    let on_screen = |world| app.viewport_position(world).unwrap();
    let lines = app
        .underlay_objects_in_window(on_screen(high), on_screen(low), rect)
        .unwrap()
        .1
        .len();
    left_out(&harness, "digest-window-left-drawing", lines);

    // Shift goes on with the part, also where the window catches only lines.
    let (above_low, above_high) = (Vec3::new(120.0, 90.0, 0.0), Vec3::new(300.0, 160.0, 0.0));
    drag(&mut harness, above_high, above_low, true);
    assert_eq!(harness.state().selection.occurrences, part);
    assert!(picked(&harness) == 0);

    // Lines alone are picked, and nothing was left out.
    drag(&mut harness, above_high, above_low, false);
    let alone = picked(&harness);
    assert!(alone > 0, "{}", harness.state().digest);
    assert!(harness.state().selection.occurrences.is_empty());
    assert!(
        !harness.state().digest.contains(" · "),
        "{}",
        harness.state().digest
    );

    // Shift goes on with lines too, over the part.
    drag(&mut harness, high, low, true);
    assert_eq!(picked(&harness), lines);
    left_out(&harness, "digest-window-left-other-kind", 1);

    // Delete takes the part and not the drawing.
    drag(&mut harness, high, low, false);
    harness.key_press(egui::Key::Delete);
    harness.step();
    let app = harness.state();
    assert_eq!(app.document.current().occurrences().count(), 0);
    assert_eq!(app.document.current().underlays().count(), 1);
    harness.state_mut().undo();
    harness.step();

    harness.state_mut().dispatch_command(AppCommand::Deselect);
    harness
        .state_mut()
        .dispatch_command(AppCommand::DrawIntoUnderlay);
    assert!(harness.state().gesture.underlay_draw.is_some());
    harness.state_mut().dispatch_command(AppCommand::Select);
    harness.step();
    drag(&mut harness, high, low, false);
    assert_eq!(picked(&harness), lines, "{}", harness.state().digest);
    left_out(&harness, "digest-window-left-parts", 1);
    // An open group of the drawing and the brush keep the window in the drawing as well, and
    // the status names what to end; then the part is taken (review 2026-12-23).
    harness
        .state_mut()
        .dispatch_command(AppCommand::DrawIntoUnderlay);
    harness.state_mut().dispatch_command(AppCommand::Select);
    assert!(harness.state().gesture.underlay_draw.is_none());
    for brush in [false, true] {
        let app = harness.state_mut();
        let on_screen = |world| app.viewport_position(world).unwrap();
        let (drawing, objects) = app
            .underlay_objects_in_window(on_screen(high), on_screen(low), rect)
            .unwrap();
        app.pick_underlay_objects(drawing, &objects, false);
        let key = if brush {
            app.dispatch_command(AppCommand::MatchProperties);
            assert!(app.selection.underlay_brush().is_some());
            "digest-window-left-parts-brush"
        } else {
            assert!(app.group_picked_underlay_objects(), "{}", app.digest);
            let group = app.selection.underlay_objects().clone();
            app.selection.set_open_underlay_group(Some(group));
            "digest-window-left-parts-group"
        };
        drag(&mut harness, high, low, false);
        left_out(&harness, key, 1);
        harness.key_press(egui::Key::Escape);
        harness.step();
        drag(&mut harness, high, low, false);
        assert_eq!(harness.state().selection.occurrences, part, "brush {brush}");
    }
}
