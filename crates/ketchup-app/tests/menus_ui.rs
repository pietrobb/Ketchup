//! The menus on a low screen: the last item of each can be reached and runs, and a display
//! switch is the same one in the View menu and in the right-click menu.

use crate::harness::Shell;
use eframe::egui::{Pos2, Rect, Vec2};
use ketchup_app::dialogs::ScriptedFileDialogs;
use ketchup_app::{AppCommand, ViewFlag};

/// A notebook with its taskbar shown.
const LOW: Vec2 = Vec2::new(1536.0, 800.0);

fn low_shell() -> Shell {
    Shell::with_dialogs_at_size(ScriptedFileDialogs::new(), LOW)
}

/// Opens a menu of the menu bar and gives its first item.
fn open(shell: &mut Shell, menu: &str) -> Rect {
    let before = shell.menu_items();
    shell.open_menu(menu);
    let bar = shell.menu_rect(menu).bottom();
    (shell.menu_items().into_iter())
        .filter(|item| !before.contains(item) && item.2.top() >= bar)
        .map(|(_, _, rect)| rect)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .expect("the menu has items")
}

/// Turns the wheel over the open menu that begins with `first` until its end shows, and
/// gives its last item.
fn last_item(shell: &mut Shell, first: Rect) -> (String, Rect) {
    shell.scroll_to_end_at(first.center());
    let mut items = shell.menu_items();
    items.retain(|(_, _, rect)| (rect.left() - first.left()).abs() < 1.0);
    items.sort_by(|a, b| a.2.bottom().total_cmp(&b.2.bottom()));
    let (name, _, rect) = items.pop().expect("the menu has items");
    (name, rect)
}

#[test]
fn the_last_item_of_every_menu_can_be_reached_on_a_low_screen() {
    let screen = Rect::from_min_size(Pos2::ZERO, LOW);
    for menu in [
        "menu-file",
        "menu-edit",
        "menu-view",
        "menu-draw",
        "menu-tools",
        "menu-model",
        "menu-window",
        "menu-plugins",
        "menu-help",
    ] {
        let mut shell = low_shell();
        let bar = shell.menu_rect(menu);
        let first = open(&mut shell, menu);
        let (name, rect) = last_item(&mut shell, first);
        assert!(screen.contains_rect(rect), "{menu}: {name} at {rect:?}");
        assert!(rect.top() >= bar.bottom(), "{menu}: {name} covers the bar");
    }
}

#[test]
fn the_last_item_of_a_long_menu_runs() {
    let mut shell = low_shell();
    let first = open(&mut shell, "menu-tools");
    let (name, rect) = last_item(&mut shell, first);
    assert_eq!(name, shell.app().command_label(AppCommand::Pan));
    shell.click_at(rect.center());
    assert_eq!(shell.app().tool_hint_key(), "hint-pan");

    let part = shell.top_face_centre(1);
    shell.click_at(part);
    shell.secondary_click_at(part);
    let edit = shell.menu_rect("context-edit");
    let (name, rect) = last_item(&mut shell, edit);
    assert_eq!(name, shell.app().command_label(AppCommand::ViewProjection));
    assert!(Rect::from_min_size(Pos2::ZERO, LOW).contains_rect(rect));
    let projection = shell.app().projection_mode();
    shell.click_at(rect.center());
    assert_ne!(shell.app().projection_mode(), projection);
}

#[test]
fn a_display_switch_is_one_switch_in_both_menus() {
    let mut shell = low_shell();
    let xray = AppCommand::View(ViewFlag::Xray);
    let label = shell.app().command_label(xray);
    let part = shell.top_face_centre(1);
    let marked = |shell: &mut Shell, on: bool| {
        shell.open_submenu("menu-display");
        assert_eq!(shell.button_is_selected(&label), on);
    };
    shell.open_menu("menu-view");
    marked(&mut shell, false);
    shell.click_command(xray);
    assert!(shell.app().view_visible(ViewFlag::Xray));

    shell.secondary_click_at(part);
    marked(&mut shell, true);
    shell.click_command(xray);
    assert!(!shell.app().view_visible(ViewFlag::Xray));

    shell.open_menu("menu-view");
    marked(&mut shell, false);
}
