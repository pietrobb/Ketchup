//! The joints panel lists the springs a document holds: which parts each joins,
//! its stiffness, free length and allowed lengths, how it is installed and its
//! catalogue item, read offscreen through AccessKit.

use crate::harness;

use eframe::egui::accesskit::Role;
use harness::Shell;
use ketchup_app::AppCommand;
use ketchup_app::dialogs::ScriptedFileDialogs;
use ketchup_model::assembly_spring::{
    AssemblySpring, AssemblySpringCharacteristic, AssemblySpringEnd, AssemblySpringId,
    AssemblySpringInstallation,
};
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, DefinitionId, DocumentStore, OccurrenceId, Transform,
};
use ketchup_model::persistence;
use std::collections::BTreeMap;
use std::path::Path;

fn spring(
    id: u64,
    allowed_compression_mm: f64,
    installation: AssemblySpringInstallation,
) -> AssemblySpring {
    AssemblySpring::new(
        AssemblySpringId(id),
        AssemblySpringEnd::on_occurrence(OccurrenceId(10), [0.0, 0.0, 0.0]),
        AssemblySpringEnd::on_occurrence(OccurrenceId(11), [5.0, 0.0, 0.0]),
        AssemblySpringCharacteristic {
            stiffness_n_per_mm: 25.0,
            free_length_mm: 60.0,
            allowed_compression_mm,
            allowed_extension_mm: 10.0,
        },
        installation,
    )
}

/// A frame and a lever joined by a compression spring from a catalogue and by a
/// spring stretched past its free length.
fn write_spring_fixture(path: &Path) {
    let definition = DefinitionId(1);
    let mut commands = vec![CanonicalCommand::CreateDefinition {
        id: definition,
        name: "Spring fixture".into(),
    }];
    for (id, name, x) in [(10, "Frame", 0.0), (11, "Lever", 80.0)] {
        commands.push(CanonicalCommand::CreateOccurrence {
            id: OccurrenceId(id),
            definition_id: definition,
            name: name.into(),
            transform: Transform::from_translation(x, 0.0, 0.0).unwrap(),
            parent: None,
            tags: Default::default(),
            visible: true,
        });
    }
    commands.push(CanonicalCommand::CreateAssemblySpring(
        spring(1, 20.0, AssemblySpringInstallation::PreloadN(200.0))
            .with_catalogue_reference("Gutekunst D-123"),
    ));
    commands.push(CanonicalCommand::CreateAssemblySpring(spring(
        2,
        20.0,
        AssemblySpringInstallation::InstalledLengthMm(64.0),
    )));
    let mut document = DocumentStore::new();
    document.apply_batch(&CommandBatch::new(commands)).unwrap();
    std::fs::write(path, persistence::save(&document.current())).unwrap();
}

fn text(shell: &Shell, key: &str, args: &[(&'static str, &str)]) -> String {
    let args = args
        .iter()
        .map(|(name, value)| (*name, (*value).to_owned()))
        .collect::<BTreeMap<_, _>>();
    shell.catalog().format(key, &args)
}

#[test]
fn joints_panel_lists_each_spring_with_its_parts_values_installation_and_catalogue_item() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("springs.ketchup");
    write_spring_fixture(&source);
    let mut shell = Shell::with_dialogs(
        ScriptedFileDialogs::new()
            .queue_open(&source)
            .always_discard(),
    );
    let title = shell.catalog().text("assembly-title");
    shell.click_role_and_label(Role::Button, &title);
    let none = shell.catalog().text("assembly-spring-none");
    assert!(
        shell.has_visible_label(&none),
        "an empty document says it has no springs"
    );

    shell.click_menu_command("menu-file", AppCommand::Open);
    shell.settle();
    assert!(!shell.has_visible_label(&none));
    let frame = text(
        &shell,
        "assembly-spring-end",
        &[("name", "Frame"), ("path", "10")],
    );
    let lever = text(
        &shell,
        "assembly-spring-end",
        &[("name", "Lever"), ("path", "11")],
    );
    let expected = [
        text(&shell, "assembly-spring-title", &[]),
        text(
            &shell,
            "assembly-spring-row",
            &[("id", "1"), ("first", &frame), ("second", &lever)],
        ),
        text(
            &shell,
            "assembly-spring-characteristic",
            &[
                ("stiffness", "25"),
                ("free", "60"),
                ("min", "40"),
                ("max", "70"),
            ],
        ),
        text(
            &shell,
            "assembly-spring-installed-push",
            &[("length", "52"), ("force", "200")],
        ),
        text(
            &shell,
            "assembly-spring-catalogue",
            &[("reference", "Gutekunst D-123")],
        ),
        text(
            &shell,
            "assembly-spring-row",
            &[("id", "2"), ("first", &frame), ("second", &lever)],
        ),
        text(
            &shell,
            "assembly-spring-installed-pull",
            &[("length", "64"), ("force", "100")],
        ),
    ];
    for label in expected {
        assert!(
            shell.has_visible_label(&label),
            "missing in the joints panel: {label}"
        );
    }
}
