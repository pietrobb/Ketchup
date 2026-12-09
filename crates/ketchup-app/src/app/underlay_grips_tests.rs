//! Grips of a line of a drawing picked alone, dragged in a headless window (Peťo
//! 2026-12-08, bod 5): an end grip takes that end where it is let go, the other staying;
//! the middle grip moves the whole line; each is one Undo step, and a click on a grip
//! changes nothing.
use super::underlay_grips::UnderlayGrip;
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, point, shell_of};
use crate::*;
use egui_kittest::Harness;

fn drag(harness: &mut Harness<'_, KetchupApp>, from: Vec3, to: Vec3) {
    let start = point(harness, from);
    let end = harness.state().viewport_position(to).unwrap() + Vec2::new(2.0, 1.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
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
    settle(harness);
}

/// Apart from the next press, so the two are not taken for a double click.
fn settle(harness: &mut Harness<'_, KetchupApp>) {
    for _ in 0..40 {
        harness.step();
    }
}

/// The grips shown, ends first, each end and the middle rounded to 1e-6 mm.
fn grips(harness: &Harness<'_, KetchupApp>) -> (Vec<[f64; 2]>, Option<[f64; 2]>) {
    let Some((_, _, grips)) = harness.state().underlay_grips() else {
        return (Vec::new(), None);
    };
    let round = |[x, y]: [f64; 2]| [(x * 1e6).round() / 1e6, (y * 1e6).round() / 1e6];
    let mut ends = grips
        .iter()
        .filter_map(|grip| match grip {
            UnderlayGrip::End(at) => Some(round(*at)),
            UnderlayGrip::Middle(_) => None,
        })
        .collect::<Vec<_>>();
    ends.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let middle = grips.iter().find_map(|grip| match grip {
        UnderlayGrip::Middle(at) => Some(round(*at)),
        UnderlayGrip::End(_) => None,
    });
    (ends, middle)
}

#[test]
fn the_grips_of_a_picked_line_move_its_end_or_the_whole_line() {
    let mut harness = shell_of(imported_alone_with(""));
    assert_eq!(grips(&harness), (Vec::new(), None));

    // The wall line, picked alone, shows its ends and middle.
    click(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    settle(&mut harness);
    assert_eq!(
        grips(&harness),
        (vec![[40.0, 20.0], [240.0, 20.0]], Some([140.0, 20.0]))
    );
    let undo = harness.state().undo_step_count();

    // A click on a grip, not a drag, changes nothing and keeps the line picked.
    click(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    settle(&mut harness);
    assert_eq!(harness.state().undo_step_count(), undo);
    assert_eq!(grips(&harness).1, Some([140.0, 20.0]));

    // Its left end onto the top end of the axis across it; the right end stays.
    drag(
        &mut harness,
        Vec3::new(40.0, 20.0, 0.0),
        Vec3::new(60.0, 150.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(
        grips(&harness),
        (vec![[60.0, 150.0], [240.0, 20.0]], Some([150.0, 85.0]))
    );

    // Its middle onto the middle of the upper axis: the whole line moves by as much.
    drag(
        &mut harness,
        Vec3::new(150.0, 85.0, 0.0),
        Vec3::new(140.0, 120.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    assert_eq!(
        grips(&harness),
        (vec![[50.0, 185.0], [230.0, 55.0]], Some([140.0, 120.0]))
    );

    // Another tool shows no grips.
    harness.state_mut().active_tool = ActiveTool::Line;
    assert_eq!(grips(&harness), (Vec::new(), None));
}
