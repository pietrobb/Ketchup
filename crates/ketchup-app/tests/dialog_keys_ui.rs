//! The keyboard belongs to the menu or dialog shown over the model: Esc closes it, letters
//! go into it, and Enter confirms its name.

use crate::harness::{Shell, ctrl};
use crate::object_selection_ui::{Scene, root};
use eframe::egui::accesskit::Role;
use eframe::egui::{self, Key, Modifiers};
use ketchup_app::dialogs::ScriptedFileDialogs;
use ketchup_app::{AppCommand, KetchupApp};
use ketchup_model::import::ImportFormat;
use std::collections::BTreeMap;

/// Esc with the only part selected closes what `open` opened, which `shown` sees, and
/// nothing else; the next Esc clears the selection.
fn escape_closes_only(
    shell: &mut Shell,
    what: &str,
    open: impl FnOnce(&mut Shell),
    shown: impl Fn(&mut Shell) -> bool,
) {
    shell.key(Key::A, ctrl());
    assert!(shell.app().selected_occurrence_count() > 0);
    open(shell);
    assert!(shown(shell), "{what} is open");
    let selected = shell.app().selected_occurrence_count();
    let revision = shell.app().document_revision();
    shell.press_key(Key::Escape);
    shell.step();
    assert!(!shown(shell), "Esc closes {what}");
    assert_eq!(shell.app().selected_occurrence_count(), selected, "{what}");
    assert_eq!(shell.app().document_revision(), revision, "{what}");
    shell.press_key(Key::Escape);
    assert_eq!(shell.app().selected_occurrence_count(), 0, "after {what}");
}

fn dialog(key: &'static str) -> impl Fn(&mut Shell) -> bool {
    move |shell| {
        let label = shell.catalog().text(key);
        shell.has_visible_label(&label)
    }
}

#[test]
fn escape_closes_the_open_menu_or_dialog_and_keeps_the_selection() {
    let directory = tempfile::tempdir().unwrap();
    let mesh = directory.path().join("tetrahedron.stl");
    std::fs::write(&mesh, crate::file_workflow::valid_ascii_tetrahedron()).unwrap();
    let mut shell =
        Shell::with_dialogs(ScriptedFileDialogs::new().queue_import(ImportFormat::Stl, &mesh));

    escape_closes_only(
        &mut shell,
        "a menu",
        |shell| shell.open_menu("menu-edit"),
        |shell| egui::Popup::is_any_open(shell.context()),
    );
    escape_closes_only(
        &mut shell,
        "the results of the command search",
        |shell| {
            shell.key(Key::K, ctrl());
            shell.step();
            shell.type_text("undo");
        },
        |shell| shell.has_visible_label("undo"),
    );
    for (menu, command, title) in [
        (
            "menu-model",
            AppCommand::RenameDefinition,
            "dialog-rename-definition-title",
        ),
        (
            "menu-model",
            AppCommand::LinearPattern,
            "dialog-linear-pattern-title",
        ),
        ("menu-help", AppCommand::Shortcuts, "shortcuts-close"),
        ("menu-help", AppCommand::About, "about-close"),
    ] {
        escape_closes_only(
            &mut shell,
            title,
            |shell| shell.click_menu_command(menu, command),
            dialog(title),
        );
    }
    escape_closes_only(
        &mut shell,
        "the review of an import",
        |shell| shell.click_import(AppCommand::ImportMeshStl),
        dialog("dialog-import-stl-title"),
    );
}

/// A window a person keeps open beside the model takes Esc only under the pointer.
#[test]
fn escape_over_the_model_leaves_a_work_window_open() {
    let mut shell = Shell::new();
    let takeoff = dialog("window-material-takeoff");
    shell.key(Key::A, ctrl());
    shell.click_menu_command("menu-window", AppCommand::MaterialTakeoff);
    shell.close_menu("menu-window");
    assert!(takeoff(&mut shell));
    let over_the_model = shell.viewport_rect().right_bottom() - egui::vec2(12.0, 60.0);
    shell.hover(over_the_model);
    shell.press_key(Key::Escape);
    assert_eq!(shell.app().selected_occurrence_count(), 0);
    assert!(takeoff(&mut shell));

    shell.key(Key::A, ctrl());
    let title = shell.catalog().text("window-material-takeoff");
    let title = shell.label_rect(&title);
    shell.hover(title.center());
    shell.press_key(Key::Escape);
    shell.step();
    assert!(!takeoff(&mut shell));
    assert!(shell.app().selected_occurrence_count() > 0);
}

/// Types `name`, whose letters are shortcuts of tools, and Enter, without a click into the
/// dialog. Only what `named` reads changes, in one Undo step.
fn types_a_name(shell: &mut Shell, name: &str, named: impl Fn(&KetchupApp) -> bool) {
    let steps = shell.app().undo_step_count();
    let hint = shell.app().tool_hint_key();
    // Nothing is stored for an empty name, and the dialog stays to take another.
    shell.key(Key::A, ctrl());
    shell.press_key(Key::Backspace);
    shell.press_key(Key::Enter);
    assert_eq!(shell.app().undo_step_count(), steps);
    shell.type_text(name);
    assert!(!named(shell.app()));
    shell.press_key(Key::Enter);
    assert!(named(shell.app()), "{}", shell.app().action_digest());
    assert_eq!(shell.app().undo_step_count(), steps + 1);
    assert_eq!(shell.app().tool_hint_key(), hint);
}

#[test]
fn a_dialog_with_a_name_takes_the_letters_and_enter() {
    let mut shell = Shell::new();
    let tag = |app: &KetchupApp, name: &str| {
        let snapshot = app.document_snapshot();
        snapshot.tags().any(|tag| tag.name() == name)
    };

    shell.key(Key::A, ctrl());
    shell.click_menu_command("menu-model", AppCommand::RenameDefinition);
    types_a_name(&mut shell, "LRM", |app| {
        let snapshot = app.document_snapshot();
        snapshot.definitions().any(|part| part.name() == "LRM")
    });

    let create = shell.catalog().text("tags-create");
    shell.click_role_and_label(Role::Button, &create);
    types_a_name(&mut shell, "PQT", |app| tag(app, "PQT"));

    // The name of another layer keeps the dialog open as well.
    shell.click_role_and_label(Role::Button, &create);
    shell.type_text("PQT");
    let steps = shell.app().undo_step_count();
    shell.press_key(Key::Enter);
    assert!(shell.app().tag_creation_visible());
    assert_eq!(shell.app().undo_step_count(), steps);
    shell.press_key(Key::Escape);

    shell.open_layer_menu("PQT");
    let arguments = BTreeMap::from([("name", "PQT".to_owned())]);
    let rename = shell.catalog().format("tags-rename", &arguments);
    shell.click_role_and_label(Role::Button, &rename);
    types_a_name(&mut shell, "ACE", |app| tag(app, "ACE"));
}

#[test]
fn a_pattern_dialog_takes_its_numbers_and_enter() {
    let mut shell = Shell::new();
    shell.key(Key::A, ctrl());
    let hint = shell.app().tool_hint_key();
    shell.click_menu_command("menu-model", AppCommand::LinearPattern);
    // A letter is no number, and no tool either.
    shell.type_text("m");
    assert_eq!(shell.app().tool_hint_key(), hint);
    shell.key(Key::A, ctrl());
    shell.type_text("250");
    // Enter shows what will be made, and Enter again makes it.
    shell.press_key(Key::Enter);
    shell.step();
    assert!(shell.app().has_occurrence_operation_preview());
    assert_eq!(shell.app().occurrence_count(), 1);
    shell.press_key(Key::Enter);
    shell.settle();
    assert!(shell.app().occurrence_count() > 1);
    assert!(!shell.app().linear_pattern_visible());
    let snapshot = shell.app().document_snapshot();
    let first = snapshot.occurrences().nth(1).unwrap();
    assert!((first.transform().matrix()[3].abs() - 250.0).abs() < 1e-9);
}

/// With no dialog Esc goes on as before: the tool, the selection, the open group.
#[test]
fn escape_without_a_dialog_ends_the_tool_then_the_selection_then_the_group() {
    let mut scene = Scene::new(false);
    scene.open(&root(10));
    scene.click(&root(12), Modifiers::NONE);
    let selected = scene.selected();
    assert!(!selected.is_empty());
    assert_eq!(scene.open_path(), "Outer");
    let at = scene.top(&root(12));
    scene.key(Key::M, Modifiers::NONE);
    scene.click_at(at);
    scene.press_key(Key::Escape);
    assert_eq!(scene.selected(), selected);
    scene.press_key(Key::Escape);
    assert!(scene.selected().is_empty());
    assert_eq!(scene.open_path(), "Outer");
    scene.press_key(Key::Escape);
    assert_eq!(scene.open_path(), "");
}

const REVIEWS: [(&str, &str, AppCommand, &str); 4] = [
    (
        "menu-tools",
        "menu-tools-analysis",
        AppCommand::ReviewStaticFea,
        "fea-review-title",
    ),
    (
        "menu-tools",
        "menu-tools-analysis",
        AppCommand::ReviewSteadyThermal,
        "thermal-review-title",
    ),
    (
        "menu-tools",
        "menu-tools-analysis",
        AppCommand::ReviewLocalPdm,
        "pdm-review-title",
    ),
    (
        "menu-file",
        "menu-file-export",
        AppCommand::ExportPresentationImage,
        "presentation-title",
    ),
];

/// The windows a person works in beside the model leave Esc over the model to it, and what
/// was typed into them stays; under the pointer Esc closes them.
#[test]
fn escape_over_the_model_leaves_a_review_open() {
    let mut shell = Shell::new();
    for (menu, submenu, command, title) in REVIEWS {
        shell.key(Key::A, ctrl());
        shell.click_submenu_command(menu, submenu, command);
        shell.step();
        let shown = dialog(title);
        assert!(
            shown(&mut shell),
            "{title}: {}",
            shell.app().action_digest()
        );
        let over_the_model = shell.viewport_rect().left_bottom() + egui::vec2(60.0, -60.0);
        shell.hover(over_the_model);
        shell.press_key(Key::Escape);
        shell.step();
        assert_eq!(shell.app().selected_occurrence_count(), 0, "{title}");
        assert!(shown(&mut shell), "{title}");

        shell.key(Key::A, ctrl());
        let heading = shell.catalog().text(title);
        let heading = shell.label_rect(&heading);
        shell.hover(heading.center());
        shell.press_key(Key::Escape);
        shell.step();
        assert!(!shown(&mut shell), "{title}");
        assert!(shell.app().selected_occurrence_count() > 0, "{title}");
        shell.press_key(Key::Escape);
    }
}

/// With the pointer over the model the keys are the model's although a review is open, and
/// over the review or in one of its fields they are not.
#[test]
fn a_review_beside_the_model_takes_the_keys_only_where_it_is_used() {
    let mut shell = Shell::new();
    for (menu, submenu, command, title) in REVIEWS {
        shell.key(Key::A, ctrl());
        shell.click_submenu_command(menu, submenu, command);
        shell.step();
        let over_the_model = shell.viewport_rect().left_bottom() + egui::vec2(60.0, -60.0);
        let select = shell.app().tool_hint_key();
        shell.hover(over_the_model);
        shell.press_key(Key::O);
        assert_ne!(shell.app().tool_hint_key(), select, "{title}");
        shell.press_key(Key::Space);
        assert_eq!(shell.app().tool_hint_key(), select, "{title}");

        let heading = shell.catalog().text(title);
        let heading = shell.label_rect(&heading);
        shell.hover(heading.center());
        shell.press_key(Key::O);
        assert_eq!(shell.app().tool_hint_key(), select, "{title}");
        shell.press_key(Key::Escape);
        assert!(!dialog(title)(&mut shell), "{title}");
        shell.press_key(Key::Escape);
    }

    // Esc in a field of the review leaves the field and touches neither it nor the selection.
    shell.key(Key::A, ctrl());
    let (menu, submenu, command, title) = REVIEWS[1];
    shell.click_submenu_command(menu, submenu, command);
    let field = shell.catalog().text("thermal-review-ambient");
    shell.focus_text_input(&field);
    let over_the_model = shell.viewport_rect().left_bottom() + egui::vec2(60.0, -60.0);
    shell.hover(over_the_model);
    let select = shell.app().tool_hint_key();
    shell.press_key(Key::O);
    assert_eq!(shell.app().tool_hint_key(), select);
    shell.press_key(Key::Escape);
    assert!(dialog(title)(&mut shell));
    assert!(shell.app().selected_occurrence_count() > 0);
    shell.press_key(Key::O);
    assert_ne!(shell.app().tool_hint_key(), select);
}

/// Behind an open menu no letter starts a tool.
#[test]
fn letters_stay_with_an_open_menu() {
    let mut shell = Shell::new();
    shell.key(Key::A, ctrl());
    let (hint, parts) = (shell.app().tool_hint_key(), shell.app().occurrence_count());
    shell.open_menu("menu-view");
    for key in [Key::L, Key::Delete, Key::Backspace] {
        shell.press_key(key);
        assert_eq!(shell.app().tool_hint_key(), hint);
        assert_eq!(shell.app().occurrence_count(), parts);
        assert!(egui::Popup::is_any_open(shell.context()));
    }
    shell.press_key(Key::Escape);
    shell.press_key(Key::L);
    assert_ne!(shell.app().tool_hint_key(), hint);
}
