//! A dimension drawn on the model shows what it measures now, whatever is done to the part
//! afterwards, and says so when nothing is left to measure (R1223og-SN-2).
use crate::harness::{BoxPart, Shell, ctrl, ctrl_shift, replace_scene_with_boxes, shift};
use crate::solids_by_hand::{at, click, idle, typed, v};
use eframe::egui::{Key, Modifiers, Vec2};
use ketchup_app::AppCommand;
use ketchup_interaction::Vec3;

/// Two boxes, "A" 300 × 200 × 100 at the origin and "B" 100 × 200 × 100 beside it.
fn window() -> Shell {
    let mut shell = Shell::new();
    replace_scene_with_boxes(
        shell.app_mut(),
        &[
            BoxPart {
                name: "A",
                size_mm: [300.0, 200.0, 100.0],
                origin_mm: [0.0; 3],
            },
            BoxPart {
                name: "B",
                size_mm: [100.0, 200.0, 100.0],
                origin_mm: [600.0, 0.0, 0.0],
            },
        ],
    );
    shell.show_exact_parts(3);
    shell
}

/// A click after a move, so the tool marks what it is near.
fn clicked(shell: &mut Shell, point: Vec3) {
    let position = at(shell, point);
    shell.move_pointer(position - Vec2::new(4.0, 2.0));
    shell.move_pointer(position);
    shell.settle();
    shell.click_at(position);
}

/// Draws a dimension between two points with its line through `line` and leaves the tool.
fn dimension(shell: &mut Shell, [from, to, line]: [Vec3; 3]) {
    shell.click_menu_command("menu-tools", AppCommand::DimensionIntoUnderlay);
    for point in [from, to, line] {
        clicked(shell, point);
    }
    let drawn = shell.app().action_digest().to_owned();
    assert!(
        drawn.starts_with("Dimension") && !drawn.contains("stays"),
        "both ends are on a part: {drawn}"
    );
    shell.press_key(Key::Escape);
    shell.press_key(Key::Escape);
    shell.press_key(Key::Space);
}

/// The depth of A along its right top edge, its line at x = 420.
fn depth_of_a(shell: &mut Shell) {
    dimension(
        shell,
        [
            v(300.0, 0.0, 100.0),
            v(300.0, 200.0, 100.0),
            v(420.0, 100.0, 100.0),
        ],
    );
    assert!(shell.paints_text("200"));
}

#[test]
fn a_dimension_shows_the_new_size_after_push_pull_and_the_old_one_after_undo() {
    let mut shell = window();
    depth_of_a(&mut shell);
    let stored = shell.app().document_snapshot().annotations().to_vec();
    shell.press_key(Key::P);
    click(&mut shell, v(150.0, 0.0, 50.0));
    typed(&mut shell, "50");
    assert!(shell.paints_text("250"), "{}", shell.app().action_digest());
    assert!(!shell.paints_text("200"));
    assert_eq!(shell.app().document_snapshot().annotations(), stored);
    // It is picked where it is drawn now: at the front of the part made deeper.
    shell.press_key(Key::Escape);
    shell.press_key(Key::Space);
    clicked(&mut shell, v(420.0, -40.0, 100.0));
    let said = shell.app().action_digest().to_owned();
    assert!(said.contains("250") && !said.contains("stays"), "{said}");
    shell.key(Key::Z, ctrl());
    idle(&mut shell);
    assert!(shell.paints_text("200") && !shell.paints_text("250"));
}

/// Cutting a pocket in the top of the part leaves its corners where they are.
#[test]
fn a_pocket_beside_the_measured_edge_changes_nothing_about_it() {
    let mut shell = window();
    depth_of_a(&mut shell);
    shell.press_key(Key::R);
    click(&mut shell, v(100.0, 60.0, 100.0));
    typed(&mut shell, "80;50");
    shell.press_key(Key::P);
    click(&mut shell, v(140.0, 85.0, 100.0));
    typed(&mut shell, "-20");
    shell.press_key(Key::Escape);
    shell.press_key(Key::Space);
    clicked(&mut shell, v(420.0, 40.0, 100.0));
    let said = shell.app().action_digest().to_owned();
    assert!(
        said.contains("200") && !said.contains("no longer"),
        "{said}"
    );
}

#[test]
fn a_dimension_of_a_deleted_part_shows_a_question_mark_and_says_why() {
    let mut shell = window();
    depth_of_a(&mut shell);
    clicked(&mut shell, v(150.0, 100.0, 100.0));
    assert_eq!(shell.app().selected_occurrence_count(), 1);
    shell.press_key(Key::Delete);
    idle(&mut shell);
    assert!(shell.paints_text("?") && !shell.paints_text("200"));
    clicked(&mut shell, v(420.0, 40.0, 100.0));
    let said = shell.app().action_digest().to_owned();
    assert!(
        said.contains("part A was deleted") && said.contains("200"),
        "{said}"
    );
    shell.press_key(Key::Delete);
    assert!(
        shell.app().document_snapshot().annotations().is_empty(),
        "a dimension that measures nothing can be deleted"
    );
    shell.key(Key::Z, ctrl());
    shell.key(Key::Z, ctrl());
    idle(&mut shell);
    assert!(shell.paints_text("200") && !shell.paints_text("?"));
}

/// The first point clicked on A and given up is not the part the next dimension is of.
#[test]
fn a_point_given_up_with_esc_leaves_its_part_out_of_the_next_dimension() {
    let mut shell = window();
    shell.click_menu_command("menu-tools", AppCommand::DimensionIntoUnderlay);
    clicked(&mut shell, v(300.0, 0.0, 100.0));
    shell.press_key(Key::Escape);
    shell.press_key(Key::Escape);
    dimension(
        &mut shell,
        [
            v(700.0, 0.0, 100.0),
            v(700.0, 200.0, 100.0),
            v(820.0, 100.0, 100.0),
        ],
    );
    clicked(&mut shell, v(150.0, 100.0, 100.0));
    shell.press_key(Key::Delete);
    idle(&mut shell);
    assert!(shell.paints_text("200") && !shell.paints_text("?"));
}

/// Made into a component and exploded again, the parts are the ones it measured.
#[test]
fn a_dimension_between_two_parts_lives_through_make_component_and_explode() {
    let mut shell = window();
    dimension(
        &mut shell,
        [
            v(300.0, 0.0, 100.0),
            v(600.0, 0.0, 100.0),
            v(450.0, -120.0, 100.0),
        ],
    );
    assert!(shell.paints_text("300"));
    clicked(&mut shell, v(150.0, 100.0, 100.0));
    let position = at(&shell, v(650.0, 100.0, 100.0));
    shell.click_at_with(position, shift());
    assert_eq!(shell.app().selected_occurrence_count(), 2);
    shell.click_menu_command("menu-model", AppCommand::MakeComponent);
    idle(&mut shell);
    assert!(
        shell.paints_text("300") && !shell.paints_text("?"),
        "{}",
        shell.app().action_digest()
    );
    shell.key(Key::G, ctrl_shift());
    idle(&mut shell);
    assert_eq!(shell.app().document_snapshot().occurrences().count(), 2);
    assert!(
        shell.paints_text("300") && !shell.paints_text("?"),
        "{}",
        shell.app().action_digest()
    );
    // And each of them is still followed on its own.
    shell.key(Key::Escape, Modifiers::NONE);
    clicked(&mut shell, v(150.0, 100.0, 100.0));
    shell.press_key(Key::Delete);
    idle(&mut shell);
    assert!(shell.paints_text("?"), "{}", shell.app().action_digest());
}

/// The depth of the part joined to another one is still the depth of that end of it; a part
/// cut with is gone.
#[test]
fn a_dimension_of_a_part_lives_through_its_union_with_another_one() {
    for (command, shown) in [
        (AppCommand::SolidUnion, "150"),
        (AppCommand::SolidSubtract, "?"),
    ] {
        let mut shell = Shell::new();
        let boxed = |name, size_mm, origin_mm| BoxPart {
            name,
            size_mm,
            origin_mm,
        };
        replace_scene_with_boxes(
            shell.app_mut(),
            &[
                boxed("A", [300.0, 200.0, 100.0], [0.0; 3]),
                boxed("B", [200.0, 150.0, 100.0], [250.0, 0.0, 0.0]),
            ],
        );
        shell.show_exact_parts(3);
        dimension(
            &mut shell,
            [
                v(450.0, 0.0, 100.0),
                v(450.0, 150.0, 100.0),
                v(560.0, 75.0, 100.0),
            ],
        );
        assert!(shell.paints_text("150"));
        shell.click_menu_command("menu-model", command);
        click(&mut shell, v(100.0, 180.0, 100.0));
        click(&mut shell, v(400.0, 100.0, 100.0));
        shell.press_key(Key::Enter);
        idle(&mut shell);
        let said = shell.app().action_digest().to_owned();
        let left = shell.app().document_snapshot().occurrences().count();
        assert_eq!(left, 1, "{command:?}: {said}");
        assert!(shell.paints_text(shown), "{command:?}: {said}");
        assert_eq!(shell.paints_text("150"), shown == "150", "{command:?}");
    }
}
