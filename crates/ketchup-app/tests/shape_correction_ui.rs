//! A size typed right after a shape is drawn corrects that shape, in the same Undo step
//! (R1223og-DR-G2).

use crate::group_shapes_ui::{drawn_outlines, grouped, moved, open_groups, placed};
use crate::harness::{Shell, ctrl, translate_occurrence};
use crate::rectangle_context_ui::{self, assert_corner, local_corners, transform};
use crate::solids_by_hand::{
    Bounds, assert_close, at, boxed_with, click, empty, idle, point_at, program_document,
    program_owns_the_document, solids, typed, upright, v,
};
use crate::typed_values_ui::lines;
use eframe::egui::Key;
use ketchup_app::AppCommand;
use ketchup_app::dialogs::ScriptedFileDialogs;
use ketchup_geometry::sketch::PrincipalPlane;
use ketchup_model::document::{GroupId, OccurrenceId};

/// The default 100 x 60 x 20 box, drawn on from above.
fn above_the_box() -> Shell {
    let mut shell = Shell::new();
    shell.click_menu_command("menu-view", AppCommand::ViewTop);
    shell.close_menu("menu-view");
    shell
}

fn enter(shell: &mut Shell, value: &str) {
    shell.type_text(value);
    shell.press_key(Key::Enter);
}

/// The bounds of the one drawn outline and its part.
#[track_caller]
fn outline(shell: &Shell) -> (Bounds, OccurrenceId) {
    let [(_, bounds, id)] = drawn_outlines(shell)[..] else {
        panic!("one outline: {}", shell.app().action_digest())
    };
    (bounds, id)
}

/// The outline drawn reaches from `low` to `high` on the top of the box.
#[track_caller]
fn assert_spans(shell: &Shell, low: [f64; 2], high: [f64; 2], what: &str) {
    let (bounds, _) = outline(shell);
    for (actual, expected) in [(bounds[0], low), (bounds[1], high)] {
        for axis in 0..2 {
            assert!(
                (actual[axis] - expected[axis]).abs() < 1e-2,
                "{what}: {bounds:?} instead of {low:?} {high:?}"
            );
        }
        assert!((actual[2] - 20.0).abs() < 1e-6, "{what}: {bounds:?}");
    }
}

/// A tool, the points clicked on the top of the box, two sizes typed after them, and the
/// ends of the outline of the second size.
type Corrected = (Key, &'static [[f64; 2]], [&'static str; 2], [[f64; 2]; 2]);

const SHAPES: [Corrected; 6] = [
    (
        Key::C,
        &[[50.0, 30.0], [62.0, 30.0]],
        ["50", "25"],
        [[25.0, 5.0], [75.0, 55.0]],
    ),
    (
        Key::N,
        &[[50.0, 30.0], [62.0, 30.0]],
        ["8", "20"],
        [[30.0, 12.679492], [70.0, 47.320508]],
    ),
    (
        Key::R,
        &[[20.0, 10.0], [60.0, 40.0]],
        ["30;10", "50;20"],
        [[20.0, 10.0], [70.0, 30.0]],
    ),
    // Toward -x and -y from its first corner, which stays.
    (
        Key::R,
        &[[80.0, 50.0], [60.0, 30.0]],
        ["30;10", "50;20"],
        [[30.0, 30.0], [80.0, 50.0]],
    ),
    (
        Key::E,
        &[[50.0, 30.0], [70.0, 30.0], [50.0, 40.0]],
        ["5", "15"],
        [[30.0, 15.0], [70.0, 45.0]],
    ),
    // The other side of its chord.
    (
        Key::A,
        &[[20.0, 20.0], [60.0, 20.0], [40.0, 30.0]],
        ["12", "-10"],
        [[20.0, 10.0], [60.0, 20.0]],
    ),
];

fn draw(shell: &mut Shell, tool: Key, points: &[[f64; 2]]) {
    shell.press_key(tool);
    for [x, y] in points {
        click(shell, v(*x, *y, 20.0));
    }
}

#[test]
fn a_size_typed_right_after_drawing_corrects_the_shape_in_one_undo_step() {
    for (tool, points, sizes, [low, high]) in SHAPES {
        let what = format!("{tool:?} {points:?}");
        let mut shell = above_the_box();
        let undo = shell.app().undo_step_count();
        draw(&mut shell, tool, points);
        let (_, drawn) = outline(&shell);
        for size in sizes {
            enter(&mut shell, size);
            assert_eq!(shell.app().undo_step_count(), undo + 1, "{what} {size}");
            assert_eq!(outline(&shell).1, drawn, "{what} {size}: the same part");
        }
        assert_spans(&shell, low, high, &what);
        assert!(
            shell.app().selected_reference().is_some(),
            "{what} stays selected"
        );
        let corrected = shell.app().canonical_digest();
        shell.key(Key::Z, ctrl());
        assert_eq!(drawn_outlines(&shell), [], "{what}: gone at once");
        shell.key(Key::Y, ctrl());
        assert_eq!(shell.app().canonical_digest(), corrected, "{what}");
        assert_spans(&shell, low, high, &what);
    }
}

/// The value box shows the size drawn under its own name, also of a shape whose size was
/// typed the first time.
#[test]
fn the_value_box_shows_the_size_that_a_value_corrects() {
    for (tool, points, [first, _], label) in [
        (SHAPES[0].0, SHAPES[0].1, SHAPES[0].2, "value-label-radius"),
        (SHAPES[1].0, SHAPES[1].1, SHAPES[1].2, "value-label-radius"),
        (
            SHAPES[2].0,
            SHAPES[2].1,
            SHAPES[2].2,
            "value-label-width-depth",
        ),
        (
            SHAPES[4].0,
            SHAPES[4].1,
            SHAPES[4].2,
            "value-label-second-radius",
        ),
    ] {
        let mut shell = above_the_box();
        let (last, begun) = points.split_last().unwrap();
        draw(&mut shell, tool, begun);
        point_at(&mut shell, v(last[0], last[1], 20.0));
        let reading = shell.app().value_input().to_owned();
        click(&mut shell, v(last[0], last[1], 20.0));
        assert_eq!(shell.app().value_input(), reading, "{tool:?}");
        enter(&mut shell, first);
        assert_eq!(shell.app().value_input(), first, "{tool:?}");
        let label = shell.catalog().text(label);
        assert!(shell.paints_text(&label), "{tool:?}: {label}");
    }
}

#[test]
fn a_size_typed_instead_of_the_last_click_is_corrected_too() {
    let mut shell = above_the_box();
    let undo = shell.app().undo_step_count();
    draw(&mut shell, Key::R, &[[20.0, 10.0]]);
    point_at(&mut shell, v(60.0, 40.0, 20.0));
    enter(&mut shell, "30;10");
    enter(&mut shell, "50;20");
    assert_spans(&shell, [20.0, 10.0], [70.0, 30.0], "typed twice");
    assert_eq!(shell.app().undo_step_count(), undo + 1);
}

#[test]
fn a_size_that_cannot_be_applied_leaves_the_shape_open_to_another_one() {
    for (tool, points, [_, size], [low, high]) in SHAPES {
        let mut shell = above_the_box();
        draw(&mut shell, tool, points);
        let drawn = shell.app().canonical_digest();
        for refused in ["0", "5+", "0;0"] {
            enter(&mut shell, refused);
            assert_eq!(shell.app().canonical_digest(), drawn, "{tool:?} {refused}");
        }
        if tool == Key::R {
            enter(&mut shell, "30");
            assert_eq!(shell.app().canonical_digest(), drawn);
            let said = shell.catalog().text("digest-rectangle-invalid-size");
            assert_eq!(shell.app().action_digest(), said);
        }
        enter(&mut shell, size);
        assert_spans(&shell, low, high, &format!("{tool:?} after a refusal"));
    }
}

/// The view may turn and the pointer may go anywhere: the shape is still the last step.
#[test]
fn moving_the_pointer_or_the_view_keeps_the_shape_open_to_a_size() {
    let mut shell = above_the_box();
    draw(&mut shell, Key::C, &[[50.0, 30.0], [62.0, 30.0]]);
    point_at(&mut shell, v(90.0, 50.0, 20.0));
    shell.click_menu_command("menu-view", AppCommand::ZoomOut);
    shell.close_menu("menu-view");
    enter(&mut shell, "25");
    assert_spans(&shell, [25.0, 5.0], [75.0, 55.0], "after the view");
}

#[test]
fn the_first_point_of_the_next_shape_ends_the_correction_and_ctrl_z_takes_it_back() {
    let mut shell = above_the_box();
    let undo = shell.app().undo_step_count();
    draw(&mut shell, Key::C, &[[30.0, 30.0], [40.0, 30.0]]);
    click(&mut shell, v(70.0, 30.0, 20.0));
    point_at(&mut shell, v(75.0, 30.0, 20.0));
    enter(&mut shell, "20");
    let spans: Vec<_> = (drawn_outlines(&shell).iter())
        .map(|(_, bounds, _)| [bounds[0][0], bounds[1][0]])
        .collect();
    for (actual, expected) in spans.iter().flatten().zip([20.0, 40.0, 50.0, 90.0]) {
        assert_close(*actual, expected, 1e-3, "both circles");
    }
    assert_eq!(shell.app().undo_step_count(), undo + 2);

    // Ctrl+Z takes back the point clicked; the circle before it is no longer corrected.
    click(&mut shell, v(50.0, 50.0, 20.0));
    shell.key(Key::Z, ctrl());
    let before = shell.app().canonical_digest();
    enter(&mut shell, "5");
    assert_eq!(shell.app().canonical_digest(), before);
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().text("digest-nothing-to-apply")
    );
    // The next one takes back the circle, then the first one.
    shell.press_key(Key::Escape);
    for left in [1, 0] {
        shell.key(Key::Z, ctrl());
        assert_eq!(drawn_outlines(&shell).len(), left);
    }
}

/// Esc, or the tool chosen again: the next value is the number of sides of the next one.
#[test]
fn after_esc_or_the_tool_chosen_again_a_number_is_the_next_polygons_sides() {
    for key in [Key::Escape, Key::N] {
        let mut shell = above_the_box();
        draw(&mut shell, Key::N, &[[30.0, 30.0], [40.0, 30.0]]);
        assert!(shell.paints_text(&shell.catalog().text("value-label-radius")));
        let before = shell.app().canonical_digest();
        shell.press_key(key);
        assert!(shell.paints_text(&shell.catalog().text("value-label-sides")));
        assert_eq!(shell.app().value_input(), "6", "{key:?}");
        enter(&mut shell, "8");
        assert_eq!(shell.app().canonical_digest(), before, "{key:?}");
        for x in [70.0, 80.0] {
            click(&mut shell, v(x, 30.0, 20.0));
        }
        let (_, segments) = shell.app().latest_profile().unwrap();
        assert_eq!(segments.len(), 8, "{key:?}");
    }
}

/// Esc and Ctrl+Z in a value being typed drop it; the shape stays, selected.
#[test]
fn a_dropped_value_leaves_the_shape_as_drawn() {
    for drops_with_esc in [true, false] {
        let mut shell = above_the_box();
        draw(&mut shell, Key::C, &[[50.0, 30.0], [62.0, 30.0]]);
        let drawn = shell.app().canonical_digest();
        shell.type_text("2");
        shell.type_text("5");
        if drops_with_esc {
            shell.press_key(Key::Escape);
        } else {
            shell.key(Key::Z, ctrl());
        }
        assert_eq!(shell.app().canonical_digest(), drawn);
        assert!(shell.app().selected_reference().is_some());
        assert_eq!(shell.app().value_input(), "");
        enter(&mut shell, "25");
        assert_eq!(shell.app().canonical_digest(), drawn);
        shell.press_key(Key::Escape);
        shell.key(Key::Z, ctrl());
        assert_eq!(drawn_outlines(&shell), []);
    }
}

#[test]
fn an_edit_of_somebody_else_between_ends_the_correction() {
    let mut shell = above_the_box();
    draw(&mut shell, Key::C, &[[50.0, 30.0], [62.0, 30.0]]);
    translate_occurrence(shell.app_mut(), 1, [200.0, 0.0, 0.0]);
    shell.settle();
    let edited = shell.app().canonical_digest();
    enter(&mut shell, "25");
    assert_eq!(shell.app().canonical_digest(), edited);
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().text("digest-nothing-to-apply")
    );
}

/// Push/Pull takes the corrected outline, a double click with it repeats the depth, and a
/// value then corrects that Push/Pull, not the shape.
#[test]
fn a_corrected_shape_is_pushed_and_the_push_is_repeated_and_corrected() {
    let mut shell = boxed_with(ScriptedFileDialogs::new());
    let whole = 100.0 * 60.0 * 20.0;
    draw(&mut shell, Key::R, &[[10.0, 10.0], [40.0, 40.0]]);
    typed(&mut shell, "20;10");
    shell.press_key(Key::P);
    typed(&mut shell, "-5");
    let volume = |shell: &Shell| {
        let [(volume, _)] = solids(shell).unwrap()[..] else {
            panic!("{}", shell.app().action_digest())
        };
        volume
    };
    assert_close(volume(&shell), whole - 1000.0, 1e-6, "pushed");

    draw(&mut shell, Key::R, &[[60.0, 10.0], [90.0, 40.0]]);
    typed(&mut shell, "10;20");
    shell.press_key(Key::P);
    let undo = shell.app().undo_step_count();
    let inside = at(&shell, v(65.0, 20.0, 20.0));
    shell.double_click_at(inside);
    idle(&mut shell);
    assert_close(volume(&shell), whole - 2000.0, 1e-6, "repeated");
    typed(&mut shell, "-10");
    assert_close(volume(&shell), whole - 3000.0, 1e-6, "corrected");
    assert_eq!(shell.app().undo_step_count(), undo + 1);
}

#[test]
fn a_shape_in_an_opened_turned_group_is_corrected_in_it() {
    let turn = crate::turned_group_ui::turn(90.0);
    let (_directory, mut shell, world) = grouped(turn, moved(0.0, 15.0, 5.0));
    open_groups(&mut shell, placed(world, 70.0, 45.0, 20.0), 2);
    shell.press_key(Key::C);
    let centre = placed(world, 40.0, 25.0, 20.0);
    click(&mut shell, centre);
    click(&mut shell, centre + v(8.0, 0.0, 0.0));
    let undo = shell.app().undo_step_count();
    enter(&mut shell, "15");
    assert_eq!(shell.app().undo_step_count(), undo);
    let (bounds, id) = outline(&shell);
    let snapshot = shell.app().document_snapshot();
    assert_eq!(
        snapshot.occurrence(id).unwrap().parent(),
        Some(GroupId(2)),
        "the opened group"
    );
    for (end, side) in [(0, -15.0), (1, 15.0)] {
        assert_close(bounds[end][0], centre.x + side, 1e-3, "across");
        assert_close(bounds[end][1], centre.y + side, 1e-3, "along");
        assert_close(bounds[end][2], centre.z, 1e-6, "level");
    }
}

#[test]
fn an_upright_rectangle_in_an_opened_component_is_corrected_in_it() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("shared.ketchup");
    let world = rectangle_context_ui::fixture(&source);
    let mut shell = Shell::with_dialogs(
        ScriptedFileDialogs::new()
            .queue_open(&source)
            .always_discard(),
    );
    shell.click_menu_command("menu-file", AppCommand::Open);
    shell.click_menu_command("menu-view", AppCommand::ZoomFit);
    let centre = shell.top_face_centre(1);
    for _ in 0..3 {
        shell.double_click_at(centre);
    }
    assert_eq!(shell.app().edit_context_depth(), 3);
    let plane = PrincipalPlane::Xz;
    rectangle_context_ui::draw(&mut shell, plane);
    // The Redo it ends with leaves nothing to correct: draw it anew.
    shell.click_menu_command("menu-edit", AppCommand::Undo);
    let features = shell.app().document_snapshot().features().count();
    let undo = shell.app().undo_step_count();
    click(&mut shell, v(0.0, 0.0, 0.0));
    click(&mut shell, v(30.0, 0.0, 15.0));
    enter(&mut shell, "40;25");
    let said = shell.app().action_digest();
    assert_eq!(shell.app().undo_step_count(), undo + 1, "{said}");
    let snapshot = shell.app().document_snapshot();
    assert_eq!(snapshot.features().count(), features + 2, "{said}");
    let (_, local) = local_corners(&shell);
    let corners: Vec<_> = local.iter().map(|p| transform(world, *p)).collect();
    for corner in [v(0.0, 0.0, 0.0), v(40.0, 0.0, 25.0)] {
        assert_corner(&corners, corner);
    }
}

/// The program stays in charge, and Push/Pull writes the corrected size into it.
#[test]
fn a_corrected_shape_leaves_the_program_in_charge() {
    let mut shell = program_document("box(\"part\", (100, 60, 20))\n", 1);
    draw(&mut shell, Key::R, &[[20.0, 10.0], [60.0, 40.0]]);
    typed(&mut shell, "30;20");
    assert!(program_owns_the_document(&shell));
    let (bounds, _) = outline(&shell);
    assert_close(bounds[1][0] - bounds[0][0], 30.0, 1e-9, "width");
    shell.press_key(Key::P);
    typed(&mut shell, "-5");
    assert!(program_owns_the_document(&shell));
    let [(volume, _)] = solids(&shell).unwrap()[..] else {
        panic!("{}", shell.app().action_digest())
    };
    assert_close(volume, 120_000.0 - 3000.0, 1e-6, "cut by the program");
}

/// The ends of every loose line on the top of the box, across it.
fn line_ends(shell: &Shell) -> Vec<[f64; 4]> {
    (lines(shell).iter())
        .map(|[from, to]| [from.x, from.y, to.x, to.y])
        .collect()
}

#[track_caller]
fn assert_lines(shell: &Shell, expected: &[[f64; 4]], what: &str) {
    let ends = line_ends(shell);
    let near = |(a, b): (&f64, &f64)| (a - b).abs() < 1e-2;
    assert!(
        ends.len() == expected.len()
            && ends
                .iter()
                .flatten()
                .zip(expected.iter().flatten())
                .all(near),
        "{what}: {ends:?} instead of {expected:?}: {}",
        shell.app().action_digest()
    );
}

/// The end was clicked and the pointer is still there: the line gets the length typed, and
/// the chain goes on from its new end.
#[test]
fn a_length_typed_with_the_pointer_at_the_clicked_end_corrects_the_line() {
    for (value, end) in [
        ("50", [60.0, 10.0]),
        ("30;40", [40.0, 50.0]),
        ("20<90", [10.0, 30.0]),
    ] {
        let mut shell = above_the_box();
        let undo = shell.app().undo_step_count();
        draw(&mut shell, Key::L, &[[10.0, 10.0], [40.0, 10.0]]);
        assert_close(
            shell.app().value_input().parse().unwrap(),
            30.0,
            1e-2,
            "its length",
        );
        enter(&mut shell, value);
        let first = [10.0, 10.0, end[0], end[1]];
        assert_lines(&shell, &[first], value);
        assert_eq!(shell.app().undo_step_count(), undo + 1, "{value}");
        click(&mut shell, v(80.0, 45.0, 20.0));
        assert_lines(&shell, &[first, [end[0], end[1], 80.0, 45.0]], value);
        for left in [1, 0] {
            shell.key(Key::Z, ctrl());
            assert_eq!(line_ends(&shell).len(), left, "{value}");
        }
    }
}

/// Corrected once, or the pointer moved away, or a direction chosen: it is the next line.
#[test]
fn the_next_value_of_a_chain_draws_the_next_line() {
    let first = [10.0, 10.0, 40.0, 10.0];
    let drawn = || {
        let mut shell = above_the_box();
        draw(&mut shell, Key::L, &[[10.0, 10.0], [40.0, 10.0]]);
        shell
    };
    let mut shell = drawn();
    enter(&mut shell, "50");
    enter(&mut shell, "0;30");
    assert_lines(
        &shell,
        &[[10.0, 10.0, 60.0, 10.0], [60.0, 10.0, 60.0, 40.0]],
        "after a correction",
    );

    let mut shell = drawn();
    point_at(&mut shell, v(40.0, 30.0, 20.0));
    enter(&mut shell, "35");
    assert_lines(&shell, &[first, [40.0, 10.0, 40.0, 45.0]], "moved away");

    // Also when the pointer comes back to the end.
    let mut shell = drawn();
    point_at(&mut shell, v(40.0, 30.0, 20.0));
    point_at(&mut shell, v(40.0, 10.0, 20.0));
    enter(&mut shell, "0;35");
    assert_lines(&shell, &[first, [40.0, 10.0, 40.0, 45.0]], "back again");

    let mut shell = drawn();
    shell.press_key(Key::ArrowLeft);
    enter(&mut shell, "35");
    assert_lines(&shell, &[first, [40.0, 10.0, 40.0, 45.0]], "along green");
}

/// What is typed is for what the pointer was at when the typing began.
#[test]
fn the_pointer_nudged_while_a_length_is_typed_still_corrects_the_line() {
    let mut shell = above_the_box();
    draw(&mut shell, Key::L, &[[10.0, 10.0], [40.0, 10.0]]);
    shell.type_text("5");
    point_at(&mut shell, v(70.0, 40.0, 20.0));
    shell.type_text("0");
    shell.press_key(Key::Enter);
    assert_lines(&shell, &[[10.0, 10.0, 60.0, 10.0]], "nudged");
}

#[test]
fn a_length_that_cannot_be_applied_leaves_the_line_and_the_chain() {
    let mut shell = above_the_box();
    draw(&mut shell, Key::L, &[[10.0, 10.0], [40.0, 10.0]]);
    let drawn = shell.app().canonical_digest();
    enter(&mut shell, "0");
    assert_eq!(shell.app().canonical_digest(), drawn);
    enter(&mut shell, "50");
    assert_lines(&shell, &[[10.0, 10.0, 60.0, 10.0]], "after a refusal");
    click(&mut shell, v(60.0, 40.0, 20.0));
    assert_eq!(line_ends(&shell).len(), 2);
}

/// A corrected line that ends where the chain began closes the outline as a click there
/// does, in the step of the line it corrects.
#[test]
fn a_corrected_line_closes_the_outline() {
    let mut shell = above_the_box();
    draw(&mut shell, Key::L, &[[10.0, 10.0]]);
    let undo = shell.app().undo_step_count();
    for step in ["30;0", "0;40"] {
        enter(&mut shell, step);
    }
    click(&mut shell, v(20.0, 45.0, 20.0));
    // From 40, 50 back to 10, 10.
    enter(&mut shell, "-30;-40");
    assert_eq!(
        line_ends(&shell).len(),
        0,
        "{}",
        shell.app().action_digest()
    );
    let [(area, ..)] = drawn_outlines(&shell)[..] else {
        panic!("{}", shell.app().action_digest())
    };
    assert_close(area, 600.0, 1e-3, "a right triangle");
    assert_eq!(shell.app().undo_step_count(), undo + 3);
    let closed = shell.app().canonical_digest();
    enter(&mut shell, "50");
    assert_eq!(shell.app().canonical_digest(), closed, "nothing to correct");
    shell.press_key(Key::Escape);
    shell.key(Key::Z, ctrl());
    assert_eq!(line_ends(&shell).len(), 2, "the two lines before it");
}

/// A correction that would cross the chain it closes is refused; the chain stays.
#[test]
fn a_corrected_line_that_would_cross_its_outline_is_refused() {
    let mut shell = above_the_box();
    draw(
        &mut shell,
        Key::L,
        &[
            [20.0, 10.0],
            [60.0, 50.0],
            [60.0, 10.0],
            [20.0, 50.0],
            [30.0, 55.0],
        ],
    );
    let drawn = shell.app().canonical_digest();
    enter(&mut shell, "0;-40");
    assert_eq!(shell.app().canonical_digest(), drawn);
    let said = shell.catalog().text("digest-shape-crosses");
    assert_eq!(shell.app().action_digest(), said);
    enter(&mut shell, "0;5");
    assert_eq!(line_ends(&shell).len(), 4);
    assert_close(line_ends(&shell)[3][3], 55.0, 1e-2, "corrected after it");
}

/// Esc and Ctrl+Z in a length being typed end the chain; the line stays as clicked.
#[test]
fn a_dropped_length_ends_the_chain_and_leaves_the_line() {
    for drops_with_esc in [true, false] {
        let mut shell = above_the_box();
        draw(&mut shell, Key::L, &[[10.0, 10.0], [40.0, 10.0]]);
        shell.type_text("5");
        if drops_with_esc {
            shell.press_key(Key::Escape);
        } else {
            shell.key(Key::Z, ctrl());
        }
        assert_lines(&shell, &[[10.0, 10.0, 40.0, 10.0]], "dropped");
        shell.key(Key::Z, ctrl());
        assert_lines(&shell, &[], "undone");
    }
}

/// The plane pinned after the first point is the one the shape is drawn in; the one pinned
/// when it is corrected is for the next shape.
#[test]
fn a_shape_is_corrected_in_the_plane_it_was_drawn_in() {
    let circles = |shell: &Shell| drawn_outlines(shell).len();
    for (key, across) in [(Key::ArrowRight, 0), (Key::ArrowLeft, 1)] {
        let mut shell = empty();
        shell.press_key(Key::C);
        click(&mut shell, v(0.0, 0.0, 0.0));
        shell.press_key(key);
        click(&mut shell, upright(key, 20.0, 0.0));
        assert_eq!(circles(&shell), 1, "{}", shell.app().action_digest());
        let undo = shell.app().undo_step_count();
        for (other, size) in [(Key::ArrowDown, "50"), (Key::ArrowUp, "30")] {
            shell.press_key(other);
            typed(&mut shell, size);
            let (bounds, _) = outline(&shell);
            assert!(
                bounds[1][across].abs() < 1e-6,
                "{key:?} {other:?}: {bounds:?}"
            );
            let radius: f64 = size.parse().unwrap();
            assert!((bounds[1][2] - radius).abs() < 0.1, "{key:?}: {bounds:?}");
            assert_eq!(shell.app().undo_step_count(), undo, "{key:?}");
        }
    }
}
