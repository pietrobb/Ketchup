//! Construction guides set out with Measure: a drag from a straight edge leaves a parallel
//! guide, one from a corner a guide point, each one Undo step; a typed distance sets it or
//! corrects it; two clicks only measure (R1223og-SN-G2).
use crate::guides_ui::{along, along_x, along_y, dashes, with_guides};
use crate::harness::{Shell, ctrl};
use crate::snap_points_ui::{assert_near, scene};
use crate::solids_by_hand::{
    at, click, idle, point_at, program_document, program_owns_the_document, typed, v,
};
use crate::turned_group_ui::{grouped, turn};

use eframe::egui::{Key, Modifiers};
use ketchup_interaction::Vec3;
use ketchup_model::document::Transform;
use ketchup_model::guide::Guide;

/// The middle third of the front upper edge of the 100 x 60 x 40 box, off its midpoint, and
/// a point on its top.
const ON_EDGE: Vec3 = Vec3::new(30.0, 0.0, 40.0);
const ON_TOP: Vec3 = Vec3::new(38.0, 26.0, 40.0);
const CORNER: Vec3 = Vec3::new(100.0, 0.0, 40.0);

fn measuring() -> Shell {
    let mut shell = scene(&[]).0;
    shell.press_key(Key::T);
    shell
}

fn guides(shell: &Shell) -> Vec<Guide> {
    shell.app().document_snapshot().guides().to_vec()
}

/// Presses at `from`, drags to `to` and holds the button there.
fn hold(shell: &mut Shell, from: Vec3, to: Vec3) {
    let [from, to] = [from, to].map(|point| at(shell, point));
    shell.move_pointer(from);
    shell.settle();
    shell.set_primary_button(from, Modifiers::NONE, true);
    for step in 1..=4_u8 {
        shell.move_pointer(from + (to - from) * (f32::from(step) / 4.0));
        shell.step();
    }
}

fn let_go(shell: &mut Shell, at_point: Vec3) {
    let position = at(shell, at_point);
    shell.set_primary_button(position, Modifiers::NONE, false);
    idle(shell);
}

fn drag(shell: &mut Shell, from: Vec3, to: Vec3) {
    hold(shell, from, to);
    let_go(shell, to);
}

#[track_caller]
fn said(shell: &Shell, key: &str) {
    assert_eq!(shell.app().action_digest(), shell.catalog().text(key));
}

#[track_caller]
fn assert_only_guide(shell: &Shell, expected: Guide, undo: usize) {
    let all = guides(shell);
    let [guide] = all.as_slice() else {
        panic!("{all:?}: {}", shell.app().action_digest());
    };
    assert!(guide.same_place(&expected), "{guide:?} is not {expected:?}");
    assert_eq!(shell.app().undo_step_count(), undo);
}

#[test]
fn a_drag_from_an_edge_leaves_a_guide_parallel_to_it_in_one_undo_step() {
    let mut shell = measuring();
    let undo = shell.app().undo_step_count();
    hold(&mut shell, ON_EDGE, ON_TOP);
    // Where it would be is seen while dragging.
    let seen = [v(10.0, 26.0, 40.0), v(90.0, 26.0, 40.0)];
    assert!(!dashes(&shell, seen).is_empty());
    assert!(guides(&shell).is_empty());
    let_go(&mut shell, ON_TOP);
    let all = guides(&shell);
    let [Guide::Line { through_mm, along }] = all.as_slice() else {
        panic!("{all:?}: {}", shell.app().action_digest());
    };
    assert_near(
        Vec3::from(*along) * along[0].signum(),
        v(1.0, 0.0, 0.0),
        "along the edge",
    );
    assert!((through_mm[2] - 40.0).abs() < 1e-6, "{through_mm:?}");
    assert!((through_mm[1] - 26.0).abs() < 0.5, "{through_mm:?}");
    let away = through_mm[1];
    let shown: f64 = shell.app().value_input().parse().unwrap();
    assert!((shown - away).abs() < 0.01, "{shown} is not {away}");
    assert_eq!(shell.app().undo_step_count(), undo + 1);
    assert_eq!(shell.app().measured_points(), None);
    shell.key(Key::Z, ctrl());
    assert!(guides(&shell).is_empty());
    shell.key(Key::Y, ctrl());
    assert_eq!(guides(&shell), all);
}

/// The distance typed while dragging, after letting go and again after that: one guide,
/// one step.
#[test]
fn a_typed_distance_sets_the_guide_and_corrects_it_in_the_same_step() {
    for (value, y) in [("600", 600.0), ("-600", -600.0)] {
        let mut shell = measuring();
        let undo = shell.app().undo_step_count() + 1;
        hold(&mut shell, ON_EDGE, ON_TOP);
        typed(&mut shell, value);
        assert_only_guide(&shell, along_x(y, 40.0), undo);
        let_go(&mut shell, ON_TOP);
        assert_only_guide(&shell, along_x(y, 40.0), undo);
        // To the side it is on, however it was typed.
        typed(&mut shell, "450");
        assert_only_guide(&shell, along_x(y.signum() * 450.0, 40.0), undo);
        typed(&mut shell, "450");
        assert_only_guide(&shell, along_x(y.signum() * 450.0, 40.0), undo);
        typed(&mut shell, "0");
        said(&shell, "digest-guide-no-distance");
        typed(&mut shell, "300");
        assert_only_guide(&shell, along_x(y.signum() * 300.0, 40.0), undo);
        shell.press_key(Key::Escape);
        shell.key(Key::Z, ctrl());
        assert!(guides(&shell).is_empty());
        assert_eq!(shell.app().undo_step_count(), undo - 1);
    }
}

/// Letting go while the distance is being typed waits for it.
#[test]
fn letting_go_before_the_typed_distance_is_confirmed_places_no_other_guide() {
    let mut shell = measuring();
    let undo = shell.app().undo_step_count();
    hold(&mut shell, ON_EDGE, ON_TOP);
    shell.type_text("6");
    shell.type_text("0");
    let_go(&mut shell, ON_TOP);
    assert!(guides(&shell).is_empty());
    assert!(!dashes(&shell, [v(-40.0, 60.0, 40.0), v(140.0, 60.0, 40.0)]).is_empty());
    shell.press_key(Key::Enter);
    assert_only_guide(&shell, along_x(60.0, 40.0), undo + 1);
}

#[test]
fn a_guide_dragged_out_is_corrected_until_something_else_is_done() {
    let mut shell = measuring();
    let undo = shell.app().undo_step_count() + 1;
    drag(&mut shell, ON_EDGE, ON_TOP);
    typed(&mut shell, "45");
    assert_only_guide(&shell, along_x(45.0, 40.0), undo);
    // The next drag leaves a second one; the first one stays.
    drag(&mut shell, v(0.0, 20.0, 40.0), v(30.0, 12.0, 40.0));
    typed(&mut shell, "70");
    let all = guides(&shell);
    assert_eq!(all.len(), 2, "{}", shell.app().action_digest());
    assert!(all[0].same_place(&along_x(45.0, 40.0)));
    assert!(all[1].same_place(&along_y(70.0, 40.0)), "{all:?}");
    assert_eq!(shell.app().undo_step_count(), undo + 1);
    // On the first one: refused, both stay.
    drag(&mut shell, v(20.0, 0.0, 40.0), v(30.0, 26.0, 40.0));
    typed(&mut shell, "45");
    said(&shell, "digest-guide-already-there");
    assert_eq!(guides(&shell).len(), 3);
    for _ in 0..3 {
        shell.key(Key::Z, ctrl());
    }
    assert!(guides(&shell).is_empty());
    typed(&mut shell, "50");
    said(&shell, "digest-guide-needs-start");
    assert!(guides(&shell).is_empty());
}

#[test]
fn two_clicks_only_measure_and_a_click_with_a_typed_distance_leaves_a_guide() {
    let mut shell = measuring();
    let undo = shell.app().undo_step_count();
    click(&mut shell, ON_EDGE);
    click(&mut shell, ON_TOP);
    let (from, to) = shell.app().measured_points().unwrap();
    assert!((from - ON_EDGE).length() < 0.5 && (to - ON_TOP).length() < 0.5);
    assert!(guides(&shell).is_empty());
    assert_eq!(shell.app().undo_step_count(), undo);
    shell.press_key(Key::Escape);
    click(&mut shell, ON_EDGE);
    point_at(&mut shell, ON_TOP);
    typed(&mut shell, "25");
    assert_only_guide(&shell, along_x(25.0, 40.0), undo + 1);
}

#[test]
fn a_drag_from_a_corner_leaves_a_guide_point() {
    let mut shell = measuring();
    let undo = shell.app().undo_step_count() + 1;
    drag(&mut shell, CORNER, v(140.0, 0.0, 40.0));
    typed(&mut shell, "300");
    let point = |x| Guide::Point {
        at_mm: [x, 0.0, 40.0],
    };
    assert_only_guide(&shell, point(400.0), undo);
    typed(&mut shell, "-20");
    assert_only_guide(&shell, point(80.0), undo);
}

/// From a guide as from an edge, and from an edge of a part in an opened turned group.
#[test]
fn a_guide_is_set_out_from_a_guide_and_from_an_edge_in_a_turned_group() {
    let shell = scene(&[]).0;
    let first = along_x(22.0, 40.0);
    let mut shell = with_guides(shell, &[first]);
    shell.press_key(Key::T);
    drag(&mut shell, v(30.0, 22.0, 40.0), v(40.0, 45.0, 40.0));
    typed(&mut shell, "15");
    let all = guides(&shell);
    assert_eq!(all[0], first);
    assert!(all[1].same_place(&along_x(37.0, 40.0)), "{all:?}");

    let (_directory, mut shell, [part, ..]) = grouped(turn(30.0), Transform::identity());
    shell.show_exact_parts(1);
    let (origin, size) = shell.app().occurrence_box_geometry(part.0).unwrap();
    let top = at(&shell, origin + v(size.x * 0.5, size.y * 0.5, size.z));
    for _ in 0..2 {
        shell.double_click_at(top);
    }
    assert_eq!(shell.app().edit_context_depth(), 2);
    // The board is 20 x 60 x 40.
    let turned = |x: f64, y: f64| {
        let (sin, cos) = 30_f64.to_radians().sin_cos();
        v(x * cos - y * sin, x * sin + y * cos, 40.0)
    };
    shell.press_key(Key::T);
    drag(&mut shell, turned(20.0, 20.0), turned(8.0, 24.0));
    typed(&mut shell, "7");
    let all = guides(&shell);
    let expected = along(turned(13.0, 0.0), turned(0.0, 1.0) - turned(0.0, 0.0));
    assert_eq!(all.len(), 1, "{}", shell.app().action_digest());
    assert!(all[0].same_place(&expected), "{all:?} is not {expected:?}");
}

/// What cannot be a guide says why and what to do, and the measurement goes on.
#[test]
fn a_guide_that_cannot_be_says_why_and_the_measurement_stays_open() {
    let mut shell = measuring();
    let undo = shell.app().undo_step_count();
    // Not from a face.
    drag(&mut shell, v(40.0, 20.0, 40.0), v(70.0, 45.0, 40.0));
    assert!(guides(&shell).is_empty());
    typed(&mut shell, "50");
    said(&shell, "digest-guide-needs-start");
    shell.press_key(Key::Escape);
    shell.press_key(Key::Escape);
    shell.press_key(Key::T);

    // Along the edge.
    drag(&mut shell, ON_EDGE, v(75.0, 0.0, 40.0));
    said(&shell, "digest-guide-no-distance");
    typed(&mut shell, "50");
    said(&shell, "digest-guide-no-way");
    point_at(&mut shell, ON_TOP);
    shell.press_key(Key::Escape);
    shell.press_key(Key::T);

    hold(&mut shell, ON_EDGE, ON_TOP);
    typed(&mut shell, "5+");
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().format(
            "digest-guide-invalid-distance",
            &std::collections::BTreeMap::from([("text", "5+".to_owned())])
        )
    );
    typed(&mut shell, "1000000000000");
    assert!(guides(&shell).is_empty());
    assert!(
        shell.app().action_digest().contains('±'),
        "{}",
        shell.app().action_digest()
    );
    typed(&mut shell, "50");
    assert_only_guide(&shell, along_x(50.0, 40.0), undo + 1);
}

/// Esc while dragging leaves nothing; after letting go it only ends the correction.
#[test]
fn esc_gives_up_a_drag_and_keeps_a_placed_guide() {
    let mut shell = measuring();
    let undo = shell.app().undo_step_count();
    hold(&mut shell, ON_EDGE, ON_TOP);
    shell.press_key(Key::Escape);
    let_go(&mut shell, ON_TOP);
    assert!(guides(&shell).is_empty());
    assert_eq!(shell.app().undo_step_count(), undo);
    drag(&mut shell, ON_EDGE, ON_TOP);
    shell.press_key(Key::Escape);
    assert_eq!(guides(&shell).len(), 1);
    typed(&mut shell, "50");
    said(&shell, "digest-guide-needs-start");
    assert_eq!(shell.app().undo_step_count(), undo + 1);
}

#[test]
fn no_guide_runs_along_a_curved_edge() {
    let drilled = "box('a', (100, 100, 30))\n\
                   hole('a', 'z+', world=(50, 50, 30), diameter=80, depth=30)\n";
    let mut shell = program_document(drilled, 1);
    shell.press_key(Key::T);
    let on_rim = |degrees: f64| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        v(50.0 + 40.0 * cos, 50.0 + 40.0 * sin, 30.0)
    };
    drag(&mut shell, on_rim(-70.0), v(90.0, 6.0, 30.0));
    said(&shell, "digest-guide-curved-edge");
    typed(&mut shell, "10");
    said(&shell, "digest-guide-curved-edge");
    assert!(guides(&shell).is_empty());
}

/// Guides are the window's: a program goes on making the parts beside them.
#[test]
fn a_guide_and_its_correction_leave_the_program_in_charge() {
    let mut shell = program_document("box('a', (100, 60, 40))\n", 1);
    shell.press_key(Key::T);
    drag(&mut shell, ON_EDGE, ON_TOP);
    typed(&mut shell, "45");
    typed(&mut shell, "50");
    assert_eq!(guides(&shell).len(), 1, "{}", shell.app().action_digest());
    assert!(guides(&shell)[0].same_place(&along_x(50.0, 40.0)));
    assert!(program_owns_the_document(&shell));
    assert_eq!(shell.app().occurrence_count(), 1);
}

/// A finished measurement is what was clicked, whichever field is typed into then, and a value
/// typed or confirmed after it sets out no guide.
#[test]
fn a_finished_measurement_stays_as_clicked_while_a_field_is_typed_into() {
    let mut shell = measuring();
    click(&mut shell, ON_EDGE);
    click(&mut shell, v(70.0, 26.0, 40.0));
    let (from, to) = shell.app().measured_points().unwrap();
    let reading = shell.app().value_input().to_owned();
    assert!(reading.starts_with("47."), "{reading}");
    let shown = |shell: &Shell| {
        shell.paints_text(&format!("{reading} mm"))
            && dashes(shell, [v(10.0, 47.7, 40.0), v(90.0, 47.7, 40.0)]).is_empty()
    };
    assert!(shown(&shell));
    let undo = shell.app().undo_step_count();
    let field = shell.catalog().text("value-label-distance");
    shell.focus_text_input(&field);
    shell.settle();
    assert!(shown(&shell), "{}", shell.app().value_input());
    shell.press_key(Key::Enter);
    idle(&mut shell);
    assert!(guides(&shell).is_empty());
    typed(&mut shell, "50");
    assert!(guides(&shell).is_empty());
    said(&shell, "digest-guide-needs-start");
    assert_eq!(shell.app().undo_step_count(), undo);
    assert_eq!(shell.app().measured_points(), Some((from, to)));
}

/// Enter on the reading as it is, taken aslant from the edge, leaves the guide through the
/// point it was read at.
#[test]
fn a_reading_confirmed_as_it_is_leaves_the_guide_through_the_point_read() {
    let mut shell = measuring();
    click(&mut shell, ON_EDGE);
    point_at(&mut shell, v(70.0, 26.0, 40.0));
    let undo = shell.app().undo_step_count() + 1;
    let field = shell.catalog().text("value-label-distance");
    shell.focus_text_input(&field);
    shell.press_key(Key::Enter);
    idle(&mut shell);
    let [Guide::Line { through_mm, .. }] = guides(&shell)[..] else {
        panic!("one guide: {}", shell.app().action_digest());
    };
    assert!((through_mm[1] - 26.0).abs() < 0.5, "{through_mm:?}");
    assert_eq!(shell.app().undo_step_count(), undo);
}
