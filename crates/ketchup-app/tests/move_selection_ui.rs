//! Move takes the selected parts, also from a corner another part shares with them
//! (review R1223og-MV-2).
use crate::harness::{BoxPart, Shell, replace_scene_with_boxes, shift};
use crate::solids_by_hand::{click, typed, v};

use eframe::egui::Key;
use ketchup_interaction::Vec3;
use ketchup_model::document::OccurrenceId;

/// Where each of two legs and the board on them begins after Move is started at `from` with
/// both legs selected and `typed` is entered, and the undo steps that took.
fn table_moved(board_first: bool, from: Vec3, value: &str) -> ([Vec3; 3], usize) {
    let mut shell = Shell::new();
    let part = |name, size_mm, origin_mm| BoxPart {
        name,
        size_mm,
        origin_mm,
    };
    let legs = [
        part("left", [40.0, 40.0, 60.0], [0.0; 3]),
        part("right", [40.0, 40.0, 60.0], [160.0, 0.0, 0.0]),
    ];
    let board = part("board", [200.0, 40.0, 10.0], [0.0, 0.0, 60.0]);
    let [left, right] = legs;
    let parts = if board_first {
        [board, left, right]
    } else {
        [left, right, board]
    };
    replace_scene_with_boxes(shell.app_mut(), &parts);
    shell.show_exact_parts(3);
    let ids = {
        let snapshot = shell.app().document_snapshot();
        ["left", "right", "board"].map(|name| {
            let mut parts = snapshot.occurrences();
            parts.find(|part| part.name() == name).unwrap().id()
        })
    };
    let origin =
        |shell: &Shell, id: OccurrenceId| shell.app().occurrence_box_geometry(id.0).unwrap().0;
    let before = ids.map(|id| origin(&shell, id));
    click(&mut shell, v(20.0, 0.0, 25.0));
    let right = crate::solids_by_hand::at(&shell, v(180.0, 0.0, 25.0));
    shell.move_pointer(right);
    shell.click_at_with(right, shift());
    assert_eq!(shell.app().selected_occurrence_count(), 2);
    let undo = shell.app().undo_step_count();
    shell.press_key(Key::M);
    click(&mut shell, from);
    typed(&mut shell, value);
    let after = ids.map(|id| origin(&shell, id));
    let moved = std::array::from_fn(|index| after[index] - before[index]);
    (moved, shell.app().undo_step_count() - undo)
}

#[test]
fn a_corner_shared_with_another_part_moves_the_selected_parts() {
    let up = v(0.0, 0.0, 50.0);
    for board_first in [true, false] {
        let moved = table_moved(board_first, v(0.0, 0.0, 60.0), "0;0;50");
        let none = Vec3::ZERO;
        assert_eq!(moved, ([up, up, none], 1), "board first: {board_first}");
    }
}

/// Away from the points of the selection the part clicked is selected and moved alone.
#[test]
fn a_click_on_another_part_moves_that_part() {
    for board_first in [true, false] {
        let moved = table_moved(board_first, v(100.0, 20.0, 70.0), "0;0;50");
        let (none, up) = (Vec3::ZERO, v(0.0, 0.0, 50.0));
        assert_eq!(moved, ([none, none, up], 1), "board first: {board_first}");
    }
}
