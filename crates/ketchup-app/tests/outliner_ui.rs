//! The rows of the outliner: they stand still under a double click, a hidden part is picked
//! and shown from its row, and the eye hides one part whatever is selected.

use crate::harness::{Shell, ctrl};
use crate::object_selection_ui::{OUTER, Scene, paths, root};
use eframe::egui::{Key, Modifiers, Vec2};
use ketchup_app::dialogs::ScriptedFileDialogs;
use ketchup_app::{AppCommand, DockTab};
use ketchup_model::document::{CanonicalCommand, OccurrenceId, TagId};
use std::collections::{BTreeMap, BTreeSet};

const LAYER: TagId = TagId(1);

/// The scene with part 11 on a layer, and the rows of its boards unfolded.
fn scene() -> Scene {
    let layered = vec![
        CanonicalCommand::CreateTag {
            id: LAYER,
            name: "Doors".to_owned(),
            visible: true,
        },
        CanonicalCommand::SetOccurrenceTags {
            id: OccurrenceId(11),
            tags: BTreeSet::from([LAYER]),
        },
    ];
    let mut scene = Scene::with(false, layered);
    scene.show_dock_tab(DockTab::Layers);
    scene.click_row("Board    9×    20 × 40 × 30 mm");
    scene
}

fn eye(shell: &Shell, key: &str, id: u64) -> String {
    let name = BTreeMap::from([("name", format!("Part {id}"))]);
    shell.catalog().format(key, &name)
}

fn click_eye(shell: &mut Shell, key: &str, id: u64) {
    let eye = eye(shell, key, id);
    shell.click_row(&eye);
}

#[test]
fn a_hidden_part_is_picked_from_its_row_and_shown_again() {
    let mut scene = scene();
    scene.click(&root(14), Modifiers::NONE);
    scene.click_menu_command("menu-edit", AppCommand::Hide);
    scene.close_menu("menu-edit");
    assert!(!scene.visible(&root(14)));
    scene.press_key(Key::Escape);
    assert!(scene.selected().is_empty());

    scene.click_row("Part 14");
    assert_eq!(scene.selected(), paths([14]));
    scene.click_menu_command("menu-edit", AppCommand::Unhide);
    assert!(scene.visible(&root(14)));
}

#[test]
fn the_eye_hides_and_shows_one_part_whatever_is_selected() {
    let mut scene = scene();
    scene.click(&root(13), Modifiers::NONE);
    let undo = scene.app().undo_step_count();
    click_eye(&mut scene, "outliner-hide-part", 14);
    assert!(!scene.visible(&root(14)));
    assert_eq!(scene.selected(), paths([13]));
    assert_eq!(scene.app().undo_step_count(), undo + 1);
    click_eye(&mut scene, "outliner-show-part", 14);
    assert!(scene.visible(&root(14)));
    assert_eq!(scene.app().undo_step_count(), undo + 2);
    scene.key(Key::Z, ctrl());
    assert!(!scene.visible(&root(14)));
    scene.key(Key::Z, ctrl());
    assert!(scene.visible(&root(14)));
    assert_eq!(scene.selected(), paths([13]));
}

/// A part hidden in an open group keeps its row there.
#[test]
fn a_part_hidden_in_an_open_group_is_shown_from_its_row() {
    let mut scene = scene();
    scene.open(&root(12));
    assert_eq!(scene.open_path(), "Outer");
    assert!(scene.app().selected_groups().is_empty());
    click_eye(&mut scene, "outliner-hide-part", 12);
    assert!(!scene.visible(&root(12)));
    click_eye(&mut scene, "outliner-show-part", 12);
    assert!(scene.visible(&root(12)));
    assert_eq!(scene.open_path(), "Outer");
}

#[test]
fn the_eye_names_the_layer_that_still_hides_the_part() {
    let mut scene = scene();
    click_eye(&mut scene, "outliner-hide-part", 11);
    assert!(scene.app_mut().set_tag_visibility(LAYER, false));
    scene.settle();
    let still_hidden = scene.catalog().format(
        "digest-part-hidden-by-layer",
        &BTreeMap::from([
            ("name", "Part 11".to_owned()),
            ("layer", "Doors".to_owned()),
        ]),
    );
    let undo = scene.app().undo_step_count();
    // The first click shows the part itself, the second has nothing left to change.
    for _ in 0..2 {
        click_eye(&mut scene, "outliner-show-part", 11);
        assert!(!scene.visible(&root(11)));
        assert_eq!(scene.app().action_digest(), still_hidden);
        assert_eq!(scene.app().undo_step_count(), undo + 1);
    }
    assert!(scene.app_mut().set_tag_visibility(LAYER, true));
    assert!(scene.visible(&root(11)));
}

/// The card of what is selected does not push the row away between the two clicks of a
/// double click (R1223og-SE-2).
#[test]
fn a_row_stands_still_under_a_double_click() {
    let mut scene = scene();
    let empty = scene.catalog().text("selection-card-empty");
    let tab = scene.catalog().text(DockTab::Program.label_key());
    let rows = ["Part 10    · Group Inner", "Part 14"];
    scene.click(&root(14), Modifiers::NONE);
    scene.press_key(Key::Escape);
    let places = |scene: &mut Scene| {
        let mut places = rows.map(|row| scene.row_rect(row)).to_vec();
        places.push(scene.label_rect(&tab));
        places
    };
    let before = places(&mut scene);
    let card = scene.label_rect(&empty);
    for row in rows {
        scene.click_row(row);
        assert_eq!(scene.app().selected_occurrence_count(), 1, "{row}");
        assert_eq!(places(&mut scene), before, "{row}");
        scene.press_key(Key::Escape);
    }
    assert!(before.iter().all(|place| place.bottom() <= card.top()));

    let count = scene.app().undo_step_count();
    let outer = scene.catalog().format(
        "outliner-group",
        &BTreeMap::from([("name", "Outer".to_owned()), ("count", "3".to_owned())]),
    );
    scene.double_click_row(&outer);
    assert_eq!(scene.open_path(), "Outer");
    assert_eq!(scene.app().undo_step_count(), count);
    scene.press_key(Key::Escape);
    scene.press_key(Key::Escape);
    assert_eq!(scene.open_path(), "");
    assert_ne!(scene.groups(), [OUTER]);
}

/// In a low window the pages keep the larger part of the dock, with a part selected too.
#[test]
fn the_list_keeps_its_place_in_a_low_window() {
    let size = Vec2::new(1280.0, 720.0);
    let mut shell = Shell::with_dialogs_at_size(ScriptedFileDialogs::new(), size);
    let tab = shell.catalog().text(DockTab::Layers.label_key());
    let empty = shell.catalog().text("selection-card-empty");
    let title = shell.catalog().text("selection-measures-title");
    for page in DockTab::ALL {
        shell.show_dock_tab(page);
        let tabs = shell.label_rect(&tab);
        let card = shell.label_rect(&empty);
        assert!(
            card.top() - tabs.bottom() > 300.0,
            "{page:?}: {tabs} {card}"
        );
        shell.click_at(shell.top_face_centre(1));
        assert_eq!(shell.app().selected_occurrence_count(), 1);
        assert_eq!(shell.label_rect(&tab), tabs, "{page:?}");
        let card_now = shell.label_rect(&title.to_uppercase());
        assert!((card_now.top() - card.top()).abs() < 8.0, "{page:?}");
        shell.press_key(Key::Escape);
    }
}
