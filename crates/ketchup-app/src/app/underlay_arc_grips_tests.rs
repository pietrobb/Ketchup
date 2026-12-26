//! The grips of an arc in a headless window (R1223og-UL-12): the ends turn about the centre,
//! the middle gives the radius and the centre moves it, one Undo step each, the arc keeping
//! its look and staying picked with its grips.
use super::underlay_edit::FindRegions;
use super::underlay_grips::UnderlayGrip;
use super::underlay_grips_tests::drag;
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, point, press, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::underlay::colors::ObjectColor;
use ketchup_model::underlay::drawn::DrawnShape;

/// A red half circle about (150, 220) on the axes.
const ARC: &str = "0\nARC\n8\naxes\n62\n1\n10\n150\n20\n220\n40\n40\n50\n0\n51\n180\n";

fn click_apart(harness: &mut Harness<'_, KetchupApp>, at: [f64; 2]) {
    click(harness, Vec3::new(at[0], at[1], 0.0));
    for _ in 0..40 {
        harness.step();
    }
}

fn at(x: f64, y: f64) -> Vec3 {
    Vec3::new(x, y, 0.0)
}

/// The centre, radius and angles of the arc picked alone, to a millionth.
fn picked_arc(app: &KetchupApp) -> [f64; 5] {
    let (underlay, ids) = app.picked_underlay_objects().expect("the arc stays picked");
    assert_eq!(ids.len(), 1);
    let snapshot = app.document.current();
    let underlay = snapshot.underlay(underlay).unwrap();
    let lines = app.cached_underlay_lines(underlay).unwrap();
    let arc = lines.arc(&underlay.edits, ids[0]).expect("an arc");
    let grips = app.underlay_grips().expect("grips").2;
    let ends = (grips.iter())
        .filter(|grip| matches!(grip, UnderlayGrip::ArcEnd { .. }))
        .count();
    assert_eq!((ends, grips.len()), (2, 4), "{grips:?}");
    let [x, y] = arc.center_mm;
    let angles = [arc.start_deg, arc.end_deg].map(|angle| angle.rem_euclid(360.0));
    [x, y, arc.radius_mm, angles[0], angles[1]].map(|value| (value * 1e6).round() / 1e6)
}

fn is(app: &KetchupApp, expected: [f64; 5]) {
    let arc = picked_arc(app);
    assert!(
        (arc.iter().zip(expected)).all(|(value, near)| (value - near).abs() < 2e-6),
        "{arc:?} is not {expected:?}: {}",
        app.digest
    );
}

fn undo_and_pick(harness: &mut Harness<'_, KetchupApp>) {
    assert!(harness.state_mut().undo());
    harness.state_mut().selection.clear();
    click_apart(harness, [150.0, 260.0]);
}

/// Takes up the grip at `grip`, points toward `way` and types `value`.
fn type_for(harness: &mut Harness<'_, KetchupApp>, grip: Vec3, way: Vec3, value: &str) {
    click(harness, grip);
    assert!(
        harness.state().underlay_grip_taken(),
        "{}",
        harness.state().digest
    );
    point(harness, way);
    let typed = egui::Event::Text(value.to_owned());
    harness.input_mut().events.push(typed);
    harness.step();
    press(harness, egui::Key::Enter);
    for _ in 0..40 {
        harness.step();
    }
}

#[test]
fn the_grips_of_an_arc_turn_its_ends_give_its_radius_and_move_it() {
    let mut harness = shell_of(imported_alone_with(ARC));
    click_apart(&mut harness, [150.0, 260.0]);
    is(harness.state(), [150.0, 220.0, 40.0, 0.0, 180.0]);
    let undo = harness.state().undo_step_count();

    // Its start onto the way to the top of the axis at (60, 150), past the zero angle.
    let toward = |x: f64, y: f64| (y - 220.0_f64).atan2(x - 150.0).to_degrees() + 360.0;
    drag(&mut harness, at(190.0, 220.0), at(60.0, 150.0));
    let start = toward(60.0, 150.0);
    is(harness.state(), [150.0, 220.0, 40.0, start, 180.0]);
    assert_eq!(harness.state().undo_step_count(), undo + 1);
    let app = harness.state();
    let (underlay, ids) = app.picked_underlay_objects().unwrap();
    let edits = app
        .document
        .current()
        .underlay(underlay)
        .unwrap()
        .edits
        .clone();
    let color = edits.colored_objects.get(&ids[0]);
    assert_eq!(color, Some(&ObjectColor::Index(1)));

    // One Undo gives the arc back; from there its middle takes it to the end of the axis.
    undo_and_pick(&mut harness);
    drag(&mut harness, at(150.0, 260.0), at(240.0, 120.0));
    let radius = 90_f64.hypot(100.0);
    is(harness.state(), [150.0, 220.0, radius, 0.0, 180.0]);

    // The radius typed, and the arc moved by its centre.
    undo_and_pick(&mut harness);
    type_for(&mut harness, at(150.0, 260.0), at(150.0, 290.0), "55");
    is(harness.state(), [150.0, 220.0, 55.0, 0.0, 180.0]);
    drag(&mut harness, at(150.0, 220.0), at(240.0, 120.0));
    is(harness.state(), [240.0, 120.0, 55.0, 0.0, 180.0]);
}

/// A distance typed for an end is how far it goes from where it was; one past the circle is
/// refused. An arc drawn in Kečup keeps its id.
#[test]
fn a_distance_typed_for_an_end_of_an_arc_is_how_far_it_goes() {
    let mut harness = shell_of(imported_alone_with(""));
    let app = harness.state_mut();
    let underlay = app.document.current().underlays().next().unwrap().id;
    let arc = DrawnShape::Arc {
        center_mm: [150.0, 220.0],
        radius_mm: 40.0,
        start_deg: 0.0,
        end_deg: 180.0,
    };
    app.draw_into_underlay(underlay, "axes", vec![arc], FindRegions::Here)
        .unwrap();
    click_apart(&mut harness, [150.0, 260.0]);
    let picked = harness.state().picked_underlay_objects();
    let undo = harness.state().undo_step_count();
    // A chord as long as the radius is a sixth of the circle.
    type_for(&mut harness, at(190.0, 220.0), at(180.0, 190.0), "40");
    is(harness.state(), [150.0, 220.0, 40.0, 300.0, 180.0]);
    assert_eq!(harness.state().picked_underlay_objects(), picked);
    assert_eq!(harness.state().undo_step_count(), undo + 1);

    type_for(&mut harness, at(110.0, 220.0), at(120.0, 250.0), "81");
    let app = harness.state();
    let refused = app.catalog.text("digest-underlay-arc-end-too-far");
    assert_eq!(app.digest, refused);
    assert_eq!(app.undo_step_count(), undo + 1);
}

/// Ortho goes along the axes, a point of a circle about its centre: the end goes where the
/// pointer is, and a distance typed for it the way the pointer went round.
#[test]
fn with_ortho_the_end_of_an_arc_still_follows_the_pointer_round_its_circle() {
    let mut harness = shell_of(imported_alone_with(ARC));
    harness.state_mut().set_ortho(true);
    click_apart(&mut harness, [150.0, 260.0]);
    drag(&mut harness, at(190.0, 220.0), at(60.0, 150.0));
    let start = (150.0_f64 - 220.0).atan2(60.0 - 150.0).to_degrees() + 360.0;
    is(harness.state(), [150.0, 220.0, 40.0, start, 180.0]);

    undo_and_pick(&mut harness);
    type_for(&mut harness, at(190.0, 220.0), at(180.0, 190.0), "40");
    is(harness.state(), [150.0, 220.0, 40.0, 300.0, 180.0]);
}
