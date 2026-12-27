//! Grips of a line of a drawing picked alone, dragged in a headless window (Peťo
//! 2026-12-08, bod 5): an end grip takes that end where it is let go, the other staying;
//! the middle grip moves the whole line; each is one Undo step. A click on a grip takes it
//! up until the next click puts it down or Esc puts it back.
use super::underlay_edit::FindRegions;
use super::underlay_grips::UnderlayGrip;
use super::underlay_snapping_tests::imported_alone_with;
use super::underlay_transform_tests::{click, point, press, shell_of};
use crate::*;
use egui_kittest::Harness;
use ketchup_model::underlay::dimension::{
    DimensionGrip, DimensionStyle, LinearDimension, plan_underlay_dimension,
};
use ketchup_model::underlay::drawn::DrawnShape;
use ketchup_model::underlay::edits::UnderlayObjectError;

pub(super) fn drag(harness: &mut Harness<'_, KetchupApp>, from: Vec3, to: Vec3) {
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
            UnderlayGrip::End(at) | UnderlayGrip::Radius { at, .. } => Some(round(*at)),
            _ => None,
        })
        .collect::<Vec<_>>();
    ends.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let middle = grips.iter().find_map(|grip| match grip {
        UnderlayGrip::Middle(at) => Some(round(*at)),
        _ => None,
    });
    (ends, middle)
}

/// The ends of the picked line.
pub(super) fn grip_ends(harness: &Harness<'_, KetchupApp>) -> Vec<[f64; 2]> {
    grips(harness).0
}

/// The corner grips and the side grips shown, each sorted.
fn corners_and_sides(harness: &Harness<'_, KetchupApp>) -> [Vec<[f64; 2]>; 2] {
    let Some((_, _, grips)) = harness.state().underlay_grips() else {
        return [Vec::new(), Vec::new()];
    };
    let round = |[x, y]: [f64; 2]| [(x * 1e6).round() / 1e6, (y * 1e6).round() / 1e6];
    let sorted = |corner: bool| {
        let mut points = grips
            .iter()
            .filter_map(|grip| match grip {
                UnderlayGrip::Corner { at, .. } if corner => Some(round(*at)),
                UnderlayGrip::Side { at, .. } if !corner => Some(round(*at)),
                _ => None,
            })
            .collect::<Vec<_>>();
        points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        points
    };
    [sorted(true), sorted(false)]
}

#[test]
fn the_grips_of_a_picked_polyline_move_a_corner_or_a_side() {
    let mut harness = shell_of(imported_alone_with(""));
    let app = harness.state_mut();
    let underlay = app.document.current().underlays().next().unwrap().id;
    let rectangle = DrawnShape::Polyline {
        points_mm: vec![
            [270.0, 160.0],
            [350.0, 160.0],
            [350.0, 230.0],
            [270.0, 230.0],
        ],
        closed: true,
    };
    app.draw_into_underlay(underlay, "axes", vec![rectangle], FindRegions::Here)
        .unwrap();
    settle(&mut harness);

    // The rectangle, picked alone, shows its four corners and the middles of its sides.
    click(&mut harness, Vec3::new(310.0, 160.0, 0.0));
    settle(&mut harness);
    assert_eq!(
        corners_and_sides(&harness),
        [
            vec![
                [270.0, 160.0],
                [270.0, 230.0],
                [350.0, 160.0],
                [350.0, 230.0]
            ],
            vec![
                [270.0, 195.0],
                [310.0, 160.0],
                [310.0, 230.0],
                [350.0, 195.0]
            ],
        ]
    );
    let undo = harness.state().undo_step_count();

    // Its top right corner onto the end of the upper axis; the other corners stay.
    drag(
        &mut harness,
        Vec3::new(350.0, 230.0, 0.0),
        Vec3::new(240.0, 120.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(
        corners_and_sides(&harness)[0],
        vec![
            [240.0, 120.0],
            [270.0, 160.0],
            [270.0, 230.0],
            [350.0, 160.0]
        ]
    );

    // That corner onto the corner next to it would leave a side of no length: refused.
    drag(
        &mut harness,
        Vec3::new(240.0, 120.0, 0.0),
        Vec3::new(350.0, 160.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1);
    let reason = UnderlayObjectError::InvalidDistance.to_string();
    assert_eq!(app.digest, edit_failed(app, &reason), "R1223og-AN-10");
    assert_eq!(
        corners_and_sides(&harness)[0],
        vec![
            [240.0, 120.0],
            [270.0, 160.0],
            [270.0, 230.0],
            [350.0, 160.0]
        ]
    );

    // The middle of its bottom side onto the end of the wall: both its corners move by as
    // much, the side keeps its length.
    drag(
        &mut harness,
        Vec3::new(310.0, 160.0, 0.0),
        Vec3::new(240.0, 20.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    assert_eq!(app.digest, app.catalog.text("digest-underlay-side-moved"));
    assert_eq!(
        corners_and_sides(&harness)[0],
        vec![[200.0, 20.0], [240.0, 120.0], [270.0, 230.0], [280.0, 20.0]]
    );
}

/// The status line of an edit of the drawing refused for `reason`.
fn edit_failed(app: &KetchupApp, reason: &str) -> String {
    app.catalog.format(
        "digest-underlay-edit-failed",
        &BTreeMap::from([("reason", reason.to_owned())]),
    )
}

/// A rectangle read from the drawing, an LWPOLYLINE, has the grips of one drawn in Kečup,
/// and its corner and side move it as they move that one; it stays the drawing's entity.
#[test]
fn the_grips_of_a_picked_polyline_of_the_drawing_move_a_corner_or_a_side() {
    let mut harness = shell_of(imported_alone_with(concat!(
        "0\nLWPOLYLINE\n8\naxes\n90\n4\n70\n1\n",
        "10\n270\n20\n160\n10\n350\n20\n160\n10\n350\n20\n230\n10\n270\n20\n230\n",
    )));
    click(&mut harness, Vec3::new(310.0, 160.0, 0.0));
    settle(&mut harness);
    assert_eq!(
        corners_and_sides(&harness),
        [
            vec![
                [270.0, 160.0],
                [270.0, 230.0],
                [350.0, 160.0],
                [350.0, 230.0]
            ],
            vec![
                [270.0, 195.0],
                [310.0, 160.0],
                [310.0, 230.0],
                [350.0, 195.0]
            ],
        ]
    );
    let undo = harness.state().undo_step_count();

    // Its top right corner onto the end of the upper axis; the other corners stay.
    drag(
        &mut harness,
        Vec3::new(350.0, 230.0, 0.0),
        Vec3::new(240.0, 120.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(
        corners_and_sides(&harness)[0],
        vec![
            [240.0, 120.0],
            [270.0, 160.0],
            [270.0, 230.0],
            [350.0, 160.0]
        ]
    );

    // The middle of its bottom side onto the end of the wall.
    drag(
        &mut harness,
        Vec3::new(310.0, 160.0, 0.0),
        Vec3::new(240.0, 20.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    assert_eq!(
        corners_and_sides(&harness)[0],
        vec![[200.0, 20.0], [240.0, 120.0], [270.0, 230.0], [280.0, 20.0]]
    );
    // Still the drawing's own polyline, with its corners where they are now; nothing added.
    let snapshot = app.document.current();
    let edits = &snapshot.underlays().next().unwrap().edits;
    assert_eq!(edits.reshaped_objects.len(), 1);
    assert!(edits.added.is_empty());
}

#[test]
fn the_grips_of_a_picked_circle_give_it_a_radius_or_move_it() {
    // A circle of radius 40 about (340, 120), right of where the upper axis ends.
    let mut harness = shell_of(imported_alone_with(
        "0\nCIRCLE\n8\naxes\n10\n340\n20\n120\n40\n40\n",
    ));
    click(&mut harness, Vec3::new(340.0, 160.0, 0.0));
    settle(&mut harness);
    assert_eq!(
        grips(&harness),
        (
            vec![
                [300.0, 120.0],
                [340.0, 80.0],
                [340.0, 160.0],
                [380.0, 120.0]
            ],
            Some([340.0, 120.0])
        )
    );
    let undo = harness.state().undo_step_count();

    // Its left quadrant onto the end of the upper axis: radius 100 about the same centre.
    drag(
        &mut harness,
        Vec3::new(300.0, 120.0, 0.0),
        Vec3::new(240.0, 120.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(
        grips(&harness),
        (
            vec![
                [240.0, 120.0],
                [340.0, 20.0],
                [340.0, 220.0],
                [440.0, 120.0]
            ],
            Some([340.0, 120.0])
        )
    );

    // Its centre onto the top end of the axis across the wall: it moves, the radius stays.
    drag(
        &mut harness,
        Vec3::new(340.0, 120.0, 0.0),
        Vec3::new(60.0, 150.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2, "{}", app.digest);
    assert_eq!(
        grips(&harness),
        (
            vec![[-40.0, 150.0], [60.0, 50.0], [60.0, 250.0], [160.0, 150.0]],
            Some([60.0, 150.0])
        )
    );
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

    // A click on a grip, not a drag, takes it up; Esc puts it back, changing nothing and
    // keeping the line picked.
    click(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    settle(&mut harness);
    assert!(harness.state().underlay_grip_taken());
    press(&mut harness, egui::Key::Escape);
    settle(&mut harness);
    assert!(!harness.state().underlay_grip_taken());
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
    let moved = app.catalog.text("digest-underlay-line-end-moved");
    assert_eq!(app.digest, moved, "R1223og-AN-10");
    let ends = (vec![[60.0, 150.0], [240.0, 20.0]], Some([150.0, 85.0]));
    assert_eq!(grips(&harness), ends);
    // That end onto the other one leaves no line: refused with the reason, still picked.
    drag(
        &mut harness,
        Vec3::new(60.0, 150.0, 0.0),
        Vec3::new(240.0, 20.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1);
    let reason = UnderlayObjectError::InvalidDistance.to_string();
    assert_eq!(app.digest, edit_failed(app, &reason));
    assert_eq!(grips(&harness), ends);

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

/// A grip is moved without holding the button (Peťo #16414 bod 5): a click takes it up, it
/// follows the pointer with the way it has gone shown live in the value box and the line
/// drawn where it goes, and the next click puts it down, one Undo step.
#[test]
fn a_grip_taken_by_a_click_follows_the_pointer_and_the_next_click_puts_it_down() {
    let mut harness = shell_of(imported_alone_with(""));
    click(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    settle(&mut harness);
    let undo = harness.state().undo_step_count();

    // The middle grip of the wall line taken up by a click.
    click(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    settle(&mut harness);
    let app = harness.state();
    assert!(app.underlay_grip_taken(), "{}", app.digest);
    assert_eq!(app.digest, app.catalog.text("digest-underlay-grip-taken"));
    assert_eq!(app.undo_step_count(), undo);

    // The pointer, no button held, over the middle of the upper axis 100 mm above.
    let over = point(&mut harness, Vec3::new(140.0, 120.0, 0.0));
    harness
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(over));
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(app.value_label_key(), "value-label-distance");
    let shown = app.value_box_length_preview().unwrap_or_default();
    let travel = app.underlay_grip_travel_mm().unwrap();
    assert!((travel - 100.0).abs() < 1.0, "{travel}");
    assert!(shown.contains(&app.user_decimal("100".into())), "{shown}");

    // The next click there puts it down: the whole line moved, one Undo step.
    click(&mut harness, Vec3::new(140.0, 120.0, 0.0));
    settle(&mut harness);
    let app = harness.state();
    assert!(!app.underlay_grip_taken());
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(
        grips(&harness),
        (vec![[40.0, 120.0], [240.0, 120.0]], Some([140.0, 120.0]))
    );
}

/// A grip dragged toward a point with a distance typed before it is let go goes that far
/// from where it was, the way the pointer took it, whatever the pointer's own distance;
/// one Undo step, and letting go after it changes nothing more (Peťo 2026-12-08, bod 5).
#[test]
fn a_distance_typed_while_a_grip_is_dragged_moves_it_that_far() {
    let mut harness = shell_of(imported_alone_with(""));
    let app = harness.state_mut();
    let underlay = app.document.current().underlays().next().unwrap().id;
    let rectangle = DrawnShape::Polyline {
        points_mm: vec![
            [270.0, 160.0],
            [350.0, 160.0],
            [350.0, 230.0],
            [270.0, 230.0],
        ],
        closed: true,
    };
    app.draw_into_underlay(underlay, "axes", vec![rectangle], FindRegions::Here)
        .unwrap();
    settle(&mut harness);
    click(&mut harness, Vec3::new(310.0, 160.0, 0.0));
    settle(&mut harness);
    let undo = harness.state().undo_step_count();

    // The top right corner taken toward the top left one, 80 mm away, and 30 typed.
    let start = point(&mut harness, Vec3::new(350.0, 230.0, 0.0));
    let toward = harness
        .state()
        .viewport_position(Vec3::new(270.0, 230.0, 0.0))
        .unwrap();
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    harness.input_mut().events.push(button(start, true));
    harness.step();
    for step in 1..=4 {
        let at = start + (toward - start) * (step as f32 / 4.0);
        harness
            .input_mut()
            .events
            .push(egui::Event::PointerMoved(at));
        harness.step();
    }
    harness
        .input_mut()
        .events
        .push(egui::Event::Text("30".to_owned()));
    harness.step();
    press(&mut harness, egui::Key::Enter);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    harness.input_mut().events.push(button(toward, false));
    harness.step();
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert_eq!(
        corners_and_sides(&harness)[0],
        vec![
            [270.0, 160.0],
            [270.0, 230.0],
            [320.0, 230.0],
            [350.0, 160.0]
        ]
    );
}

/// R1223og-UL-G4: a grip taken up goes by a typed step along the axes, or a length and an
/// angle, wherever the pointer is.
#[test]
fn a_grip_goes_by_a_typed_step_or_a_length_at_an_angle() {
    let mut harness = shell_of(imported_alone_with(""));
    click(&mut harness, Vec3::new(140.0, 20.0, 0.0));
    settle(&mut harness);
    let undo = harness.state().undo_step_count();
    let steps = [
        ("200;0", vec![[40.0, 20.0], [440.0, 20.0]]),
        ("100<90", vec![[40.0, 20.0], [440.0, 120.0]]),
    ];
    for (index, (value, ends)) in steps.into_iter().enumerate() {
        let from = grips(&harness).0[1];
        click(&mut harness, Vec3::new(from[0], from[1], 0.0));
        settle(&mut harness);
        assert!(harness.state().underlay_grip_taken(), "{value}");
        type_value(&mut harness, value);
        let app = harness.state();
        assert_eq!(app.undo_step_count(), undo + index + 1, "{}", app.digest);
        assert_eq!(grips(&harness).0, ends, "{value}");
    }
    let from = grips(&harness).0[1];
    click(&mut harness, Vec3::new(from[0], from[1], 0.0));
    settle(&mut harness);
    type_value(&mut harness, "1;2;3");
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 2);
    assert_eq!(app.digest, app.catalog.text("digest-offset-invalid"));
}

fn type_value(harness: &mut Harness<'_, KetchupApp>, value: &str) {
    let events = &mut harness.input_mut().events;
    events.push(egui::Event::Text(value.to_owned()));
    harness.step();
    press(harness, egui::Key::Enter);
    settle(harness);
}

/// The six grips of the picked dimension, by grip, rounded to 1e-6 mm.
fn dimension_grips(harness: &Harness<'_, KetchupApp>) -> Vec<(DimensionGrip, [f64; 2])> {
    let Some((_, _, grips)) = harness.state().underlay_grips() else {
        return Vec::new();
    };
    let round = |[x, y]: [f64; 2]| [(x * 1e6).round() / 1e6, (y * 1e6).round() / 1e6];
    grips
        .iter()
        .filter_map(|grip| match grip {
            UnderlayGrip::Dimension { at, grip } => Some((*grip, round(*at))),
            _ => None,
        })
        .collect()
}

/// A dimension of the drawing picked alone shows Peťo's six grips (bod 9); its second point
/// dragged onto the end of the upper axis measures anew, one Undo step, and Undo takes it
/// back.
#[test]
fn a_picked_dimension_shows_six_grips_and_a_dragged_one_measures_anew() {
    let mut harness = shell_of(imported_alone_with(""));
    let app = harness.state_mut();
    let underlay = app.document.current().underlays().next().unwrap().id;
    let dimension = LinearDimension::new(
        [270.0, 200.0],
        [350.0, 200.0],
        [270.0, 250.0],
        0.0,
        DimensionStyle::for_scale(1.0),
    );
    app.edit_underlay_drawing(underlay, FindRegions::Here, |snapshot, _| {
        plan_underlay_dimension(snapshot, underlay, "axes", dimension)
    })
    .unwrap();
    settle(&mut harness);

    click(&mut harness, Vec3::new(290.0, 250.0, 0.0));
    settle(&mut harness);
    let grips = dimension_grips(&harness);
    assert_eq!(grips.len(), 6, "{grips:?}");
    let at = |grip| grips.iter().find(|(own, _)| *own == grip).unwrap().1;
    assert_eq!(at(DimensionGrip::First), [270.0, 200.0]);
    assert_eq!(at(DimensionGrip::Second), [350.0, 200.0]);
    assert_eq!(at(DimensionGrip::FirstEnd), [270.0, 250.0]);
    assert_eq!(at(DimensionGrip::SecondEnd), [350.0, 250.0]);
    assert_eq!(at(DimensionGrip::Line), [310.0, 250.0]);
    let undo = harness.state().undo_step_count();

    drag(
        &mut harness,
        Vec3::new(350.0, 200.0, 0.0),
        Vec3::new(240.0, 120.0, 0.0),
    );
    let app = harness.state();
    assert_eq!(app.undo_step_count(), undo + 1, "{}", app.digest);
    assert!(app.digest.ends_with(": 30"), "{}", app.digest);
    let grips = dimension_grips(&harness);
    let at = |grip| grips.iter().find(|(own, _)| *own == grip).unwrap().1;
    assert_eq!(at(DimensionGrip::Second), [240.0, 120.0]);
    assert_eq!(
        at(DimensionGrip::SecondEnd),
        [240.0, 250.0],
        "the line stays"
    );

    harness.state_mut().undo();
    settle(&mut harness);
    let grips = dimension_grips(&harness);
    assert_eq!(
        grips
            .iter()
            .find(|(own, _)| *own == DimensionGrip::Second)
            .map(|g| g.1),
        Some([350.0, 200.0])
    );
}
