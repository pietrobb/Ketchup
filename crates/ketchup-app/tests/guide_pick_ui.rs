//! A construction guide is picked with Select by its dashes, deleted alone or with all others,
//! and hidden, and never takes a part with it (R1223og-SN-G2).
use crate::guides_ui::{along_x, along_y, dashes, with_guides};
use crate::harness::{self, Shell, ctrl};
use crate::snap_points_ui::scene;
use crate::solids_by_hand::{at, empty, v};

use eframe::egui::{Key, Vec2};
use ketchup_app::{AppCommand, ViewFlag};
use ketchup_interaction::Vec3;
use ketchup_model::guide::Guide;

/// The top of the 100 x 60 x 40 box, both guides across it.
const ALONG_X: Vec3 = Vec3::new(85.0, 22.0, 40.0);
const ALONG_Y: Vec3 = Vec3::new(64.0, 48.0, 40.0);
const BESIDE: Vec3 = Vec3::new(30.0, 45.0, 40.0);

fn boxed_guides() -> [Guide; 2] {
    [along_x(22.0, 40.0), along_y(64.0, 40.0)]
}

fn box_with_guides() -> Shell {
    with_guides(scene(&[]).0, &boxed_guides())
}

fn guides(shell: &Shell) -> Vec<Guide> {
    shell.app().document_snapshot().guides().to_vec()
}

/// Clicks `point` alone, not as the second click of a double click.
fn click_once(shell: &mut Shell, point: Vec3) {
    let position = at(shell, point) + Vec2::new(0.0, 2.0);
    shell.move_pointer(position - Vec2::new(30.0, 30.0));
    for _ in 0..60 {
        shell.step();
    }
    shell.click_at(position);
}

fn said(shell: &Shell, key: &str) {
    assert_eq!(shell.app().action_digest(), shell.catalog().text(key));
}

/// Clicks the row of `command` in the right-click menu opened at `point`.
fn choose_at(shell: &mut Shell, point: Vec3, command: AppCommand) {
    let label = shell.app().command_label(command);
    let rows = |shell: &Shell| {
        (shell.menu_items().into_iter())
            .filter(|(text, _, _)| *text == label)
            .map(|(_, _, rect)| rect.center())
            .collect::<Vec<_>>()
    };
    let before = rows(shell);
    let position = at(shell, point);
    shell.secondary_click_at(position);
    let row = (rows(shell).into_iter())
        .find(|row| !before.contains(row))
        .expect("the command in the right-click menu");
    shell.click_at(row);
}

#[test]
fn a_guide_is_deleted_by_the_key_the_menu_and_the_right_click_menu_and_the_part_stays() {
    let mut shell = box_with_guides();
    let undo = shell.app().undo_step_count();
    for way in ["key", "menu", "right click"] {
        if way == "right click" {
            choose_at(&mut shell, ALONG_X, AppCommand::Delete);
        } else {
            click_once(&mut shell, ALONG_X);
            said(&shell, "digest-guide-picked");
            assert_eq!(shell.app().picked_guide(), Some(boxed_guides()[0]));
            assert_eq!(shell.app().selected_occurrence_count(), 0);
            if way == "key" {
                shell.press_key(Key::Delete);
            } else {
                shell.click_menu_command("menu-edit", AppCommand::Delete);
            }
        }
        said(&shell, "digest-guide-deleted");
        assert_eq!(guides(&shell), boxed_guides()[1..], "{way}");
        assert_eq!(shell.app().occurrence_count(), 1, "{way}");
        assert_eq!(shell.app().undo_step_count(), undo + 1, "{way}");
        assert!(!shell.app().command_is_enabled(AppCommand::Delete), "{way}");
        shell.key(Key::Z, ctrl());
        assert_eq!(guides(&shell), boxed_guides(), "{way}");
    }
}

/// Where guides cross, clicks take one after the other and then the part under them.
#[test]
fn a_click_on_the_picked_guide_goes_through_to_the_next_one_and_then_to_the_part() {
    let mut shell = box_with_guides();
    let crossing = v(64.0, 22.0, 40.0);
    let mut picked = Vec::new();
    for _ in 0..2 {
        click_once(&mut shell, crossing);
        picked.extend(shell.app().picked_guide());
        assert_eq!(shell.app().selected_occurrence_count(), 0);
    }
    assert!(boxed_guides().iter().all(|guide| picked.contains(guide)));
    click_once(&mut shell, crossing);
    assert_eq!(shell.app().picked_guide(), None);
    assert_eq!(shell.app().selected_occurrence_count(), 1);
    assert_eq!(shell.app().edit_context_depth(), 0);
    click_once(&mut shell, ALONG_Y);
    assert_eq!(shell.app().picked_guide(), Some(boxed_guides()[1]));
    click_once(&mut shell, BESIDE);
    assert_eq!(shell.app().picked_guide(), None);
    assert_eq!(shell.app().selected_occurrence_count(), 1);
}

#[test]
fn a_guide_point_is_picked_by_its_cross() {
    let point = v(40.0, 30.0, 0.0);
    let mark = Guide::Point {
        at_mm: point.to_array(),
    };
    let mut shell = with_guides(empty(), &[along_x(90.0, 0.0), mark]);
    click_once(&mut shell, point);
    said(&shell, "digest-guide-point-picked");
    shell.press_key(Key::Delete);
    said(&shell, "digest-guide-point-deleted");
    assert_eq!(guides(&shell), [along_x(90.0, 0.0)]);
}

/// Esc, another selection and hiding let the guide go, so a later Delete takes none.
#[test]
fn a_guide_picked_before_something_else_is_not_deleted_later() {
    for way in ["escape", "select all", "hide", "undo"] {
        let mut shell = box_with_guides();
        if way == "undo" {
            click_once(&mut shell, ALONG_Y);
            shell.press_key(Key::Delete);
        }
        click_once(&mut shell, ALONG_X);
        assert!(shell.app().command_is_enabled(AppCommand::Delete), "{way}");
        match way {
            "escape" => shell.press_key(Key::Escape),
            "select all" => {
                shell.key(Key::A, ctrl());
                assert_eq!(shell.app().selected_occurrence_count(), 1);
                shell.press_key(Key::Escape);
            }
            "hide" => {
                choose_at(&mut shell, ALONG_X, AppCommand::View(ViewFlag::Guides));
                said(&shell, "digest-guides-hidden");
                assert!(dashes(&shell, [v(0.0, 22.0, 40.0), ALONG_X]).is_empty());
                shell.app_mut().toggle_view(ViewFlag::Guides);
                shell.settle();
            }
            // The step that deleted the other guide, not this one: it stays picked.
            _ => {
                shell.key(Key::Z, ctrl());
                assert_eq!(guides(&shell), boxed_guides());
                shell.press_key(Key::Delete);
                assert_eq!(guides(&shell), boxed_guides()[1..]);
                continue;
            }
        }
        assert_eq!(shell.app().picked_guide(), None, "{way}");
        assert!(!shell.app().command_is_enabled(AppCommand::Delete), "{way}");
        shell.press_key(Key::Delete);
        assert_eq!(guides(&shell), boxed_guides(), "{way}");
        assert_eq!(shell.app().occurrence_count(), 1, "{way}");
    }
}

#[test]
fn delete_guides_removes_all_in_one_step_hidden_ones_too() {
    let mut shell = box_with_guides();
    let undo = shell.app().undo_step_count();
    shell.app_mut().toggle_view(ViewFlag::Guides);
    shell.click_menu_command("menu-edit", AppCommand::DeleteGuides);
    shell.close_menu("menu-edit");
    assert_eq!(
        shell.app().action_digest(),
        shell.catalog().format(
            "digest-guides-deleted",
            &std::collections::BTreeMap::from([("count", "2".to_owned())])
        )
    );
    assert!(guides(&shell).is_empty());
    assert_eq!(shell.app().occurrence_count(), 1);
    assert_eq!(shell.app().undo_step_count(), undo + 1);
    assert!(!shell.app().command_is_enabled(AppCommand::DeleteGuides));
    shell.key(Key::Z, ctrl());
    assert_eq!(guides(&shell), boxed_guides());
}

/// Guides run across the whole view: a selection window begun on one is drawn all the same,
/// a click with Shift adds the part under one to the selection and a double click opens it.
#[test]
fn a_guide_is_in_the_way_of_no_window_no_click_with_shift_and_no_double_click() {
    let (shell, _) = scene(&[([140.0, 0.0, 0.0], 40.0)]);
    let guide = along_x(-30.0, 0.0);
    let mut shell = with_guides(shell, &[guide, along_x(22.0, 40.0)]);
    let on_guide = at(&shell, v(170.0, -30.0, 0.0));
    // Right to left, over both.
    let across = at(&shell, v(20.0, 30.0, 40.0));
    shell.drag(on_guide, across);
    assert_eq!(shell.app().picked_guide(), None);
    assert_eq!(shell.app().selected_occurrence_count(), 2);
    // A window that catches nothing leaves nothing picked either.
    shell.drag(on_guide, on_guide - Vec2::new(12.0, 8.0));
    assert_eq!(shell.app().picked_guide(), None);

    click_once(&mut shell, BESIDE);
    assert_eq!(shell.app().selected_occurrence_count(), 1);
    let other = at(&shell, v(180.0, 22.0, 40.0));
    shell.click_at_with(other, harness::shift());
    assert_eq!(shell.app().selected_occurrence_count(), 2);

    let under_guide = at(&shell, ALONG_X);
    shell.double_click_at(under_guide);
    assert_eq!(shell.app().edit_context_depth(), 1);
}
