//! Delete and Cut of what a program makes, whole groups too, are written into the program; an
//! edit it cannot take lets it go and says so until the user answers.

use crate::group_copy_ui::{enter, tap_ctrl};
use crate::harness::{Shell, ctrl};
use eframe::egui::{Key, Pos2};
use ketchup_app::AppCommand;
use ketchup_application::{DocumentSession, SaveOptions, SessionSettings};
use ketchup_interaction::Vec3;
use ketchup_model::document::{RuleProgramSource, Snapshot};
use std::collections::BTreeSet;

/// Two boards in the group "pair", which lies with "c" in "row", and "d" on its own.
const ROW: &str = "a = box(\"a\", (20, 60, 40))\n\
    b = box(\"b\", (20, 60, 40), at=(60, 0, 0))\n\
    pair = group(\"pair\", [a, b])\n\
    c = box(\"c\", (20, 60, 40), at=(120, 0, 0))\n\
    group(\"row\", [pair, c])\n\
    d = box(\"d\", (20, 60, 40), at=(200, 0, 0))\n";

pub(crate) struct Program {
    pub(crate) shell: Shell,
    directory: tempfile::TempDir,
}

impl Program {
    pub(crate) fn new(source: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("row.ketchup");
        let mut session = DocumentSession::new(SessionSettings::default());
        let program = RuleProgramSource {
            variants: Default::default(),
            file_name: "row.star".into(),
            source: source.into(),
            overrides: Default::default(),
        };
        session.apply_rule_program(program, false).unwrap();
        session
            .save(&path, SaveOptions { overwrite: true })
            .unwrap();
        let mut shell = Shell::new();
        assert!(shell.app_mut().open_document_path(&path));
        shell.show_exact_parts(2);
        shell.click_menu_command("menu-view", AppCommand::ViewTop);
        Self { shell, directory }
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        self.shell.app().document_snapshot()
    }

    pub(crate) fn said(&self) -> String {
        self.shell.app().action_digest().to_owned()
    }

    /// The program that owns the document as it is saved now.
    pub(crate) fn source(&mut self) -> Option<String> {
        self.shell.key(Key::S, ctrl());
        assert!(self.shell.wait_until(|shell| {
            shell.step();
            !shell.app().is_dirty()
        }));
        // The note that the file is being saved has the keyboard for one more frame.
        self.shell.step();
        // The window keeps its own file locked.
        let read = self.directory.path().join("read.ketchup");
        std::fs::copy(self.directory.path().join("row.ketchup"), &read).unwrap();
        let saved = DocumentSession::open(&read, SessionSettings::default()).unwrap();
        saved.rule_program().map(|program| program.source.clone())
    }

    pub(crate) fn parts(&self) -> BTreeSet<String> {
        let snapshot = self.snapshot();
        let names = snapshot.occurrences().map(|part| part.name().to_owned());
        names.collect()
    }

    pub(crate) fn groups(&self) -> BTreeSet<String> {
        let snapshot = self.snapshot();
        let names = snapshot.groups().map(|group| group.name().to_owned());
        names.collect()
    }

    pub(crate) fn selected_groups(&self) -> Vec<String> {
        let snapshot = self.snapshot();
        let ids = self.shell.app().selected_groups();
        ids.iter()
            .map(|id| snapshot.group(*id).unwrap().name().to_owned())
            .collect()
    }

    /// The point of the view over (x, y) at the height of a board's top.
    pub(crate) fn top(&self, x: f64, y: f64) -> Pos2 {
        let point = self.shell.app().viewport_position(Vec3::new(x, y, 40.0));
        point.unwrap()
    }

    pub(crate) fn click(&mut self, x: f64, y: f64) {
        self.shell.press_key(Key::Space);
        self.shell.click_at(self.top(x, y));
    }

    pub(crate) fn detach_notice(&self) -> bool {
        let title = self.shell.catalog().text("program-detached-title");
        self.shell.paints_text(&title)
    }
}

fn names<const N: usize>(names: [&str; N]) -> BTreeSet<String> {
    names.into_iter().map(str::to_owned).collect()
}

#[test]
fn a_part_cut_from_a_program_is_removed_in_it_and_can_be_pasted() {
    let mut row = Program::new(ROW);
    row.click(210.0, 30.0);
    row.shell.click_menu_command("menu-edit", AppCommand::Cut);
    assert_eq!(row.parts(), names(["a", "b", "c"]), "{}", row.said());
    let left = ROW.lines().take(5).map(|line| format!("{line}\n"));
    let left: String = left.collect();
    assert_eq!(row.source(), Some(left), "{}", row.said());
    assert!(!row.detach_notice());

    row.shell.click_menu_command("menu-edit", AppCommand::Paste);
    assert_eq!(row.parts(), names(["a", "b", "c", "d"]), "{}", row.said());
    assert!(
        row.detach_notice(),
        "a pasted part is no part of the program"
    );
    let snapshot = row.snapshot();
    let pasted = snapshot.occurrences().find(|part| part.name() == "d");
    let matrix = *pasted.unwrap().transform().matrix();
    assert_eq!([matrix[3], matrix[7]], [300.0, 100.0]);
    row.shell.show_exact_parts(2);
    let item = row
        .shell
        .app()
        .occurrence_box_geometry(pasted.unwrap().id().0)
        .unwrap();
    assert_eq!(item.1, Vec3::new(20.0, 60.0, 40.0));

    row.shell.key(Key::Z, ctrl());
    row.shell.key(Key::Z, ctrl());
    assert_eq!(row.source().as_deref(), Some(ROW));
}

#[test]
fn a_whole_group_of_a_program_is_deleted_and_cut_in_it() {
    for command in [AppCommand::Delete, AppCommand::Cut] {
        let mut row = Program::new(ROW);
        row.click(10.0, 30.0);
        assert_eq!(row.selected_groups(), ["row"]);
        row.shell.click_menu_command("menu-edit", command);
        assert_eq!(row.parts(), names(["d"]), "{}", row.said());
        assert_eq!(row.groups(), names([]));
        let last = ROW.lines().next_back().map(|line| format!("{line}\n"));
        assert_eq!(row.source(), last, "{command:?}: {}", row.said());
        assert!(!row.detach_notice());
        row.shell.key(Key::Z, ctrl());
        assert_eq!(row.source().as_deref(), Some(ROW));
        assert_eq!(row.selected_groups(), ["row"], "what came back is selected");
    }
}

/// The group around it stays and no longer names the one deleted.
#[test]
fn a_group_inside_another_is_deleted_in_the_program() {
    let mut row = Program::new(ROW);
    row.shell.double_click_at(row.top(10.0, 30.0));
    row.shell.click_at(row.top(10.0, 30.0));
    assert_eq!(row.selected_groups(), ["pair"]);
    row.shell.press_key(Key::Delete);
    assert_eq!(row.parts(), names(["c", "d"]), "{}", row.said());
    assert_eq!(row.groups(), names(["row"]));
    let source = row.source().unwrap_or_else(|| panic!("{}", row.said()));
    assert!(source.contains("group(\"row\", [c])"), "{source}");
    assert!(!source.contains("pair"), "{source}");
}

/// The call of the program's own function made the whole group, so the call goes.
#[test]
fn a_group_a_function_makes_goes_with_its_call() {
    let source = "def door(name, x):\n    \
            leaf = box(name + \" leaf\", (20, 60, 40), at=(x, 0, 0))\n    \
            knob = box(name + \" knob\", (20, 20, 40), at=(x + 40, 0, 0))\n    \
            group(name, [leaf, knob])\n\
        door(\"left\", 0)\n\
        door(\"right\", 120)\n";
    let mut doors = Program::new(source);
    doors.click(10.0, 30.0);
    assert_eq!(doors.selected_groups(), ["left"]);
    doors.shell.press_key(Key::Delete);
    assert_eq!(doors.groups(), names(["right"]), "{}", doors.said());
    let left = source.replace("door(\"left\", 0)\n", "");
    assert_eq!(doors.source(), Some(left), "{}", doors.said());
}

/// One line makes both groups, so the program cannot lose one of them: the document lets it
/// go, and the notice says it.
#[test]
fn a_group_the_program_cannot_lose_alone_detaches_it_with_the_notice() {
    let source = "for x in [0, 120]:\n    \
            leaf = box(\"leaf %d\" % x, (20, 60, 40), at=(x, 0, 0))\n    \
            group(\"door %d\" % x, [leaf])\n";
    let mut doors = Program::new(source);
    doors.click(10.0, 30.0);
    doors.shell.press_key(Key::Delete);
    assert_eq!(doors.groups(), names(["door 120"]), "{}", doors.said());
    assert!(doors.detach_notice());
    assert_eq!(doors.source(), None);
}

/// A typed value makes the same copy again, so the notice about it stays until it is answered
/// and its button takes that copy back.
#[test]
fn the_notice_of_a_detached_program_outlives_a_typed_correction() {
    let mut row = Program::new(ROW);
    row.click(210.0, 30.0);
    row.shell.click_command(AppCommand::Move);
    row.shell.click_at(row.top(210.0, 30.0));
    tap_ctrl(&mut row.shell);
    enter(&mut row.shell, "0;300;0");
    assert!(row.detach_notice(), "{}", row.said());
    enter(&mut row.shell, "400");
    assert_eq!(row.parts().len(), 5, "{}", row.said());
    assert!(row.detach_notice(), "after a typed distance");
    enter(&mut row.shell, "x2");
    assert_eq!(row.snapshot().occurrences().count(), 6);
    assert!(row.detach_notice(), "after x2");
    let undo = row.shell.catalog().text("program-detached-undo");
    row.shell.click_button_label(&undo);
    assert_eq!(row.source().as_deref(), Some(ROW));
    assert!(!row.detach_notice());
}

/// What the program answers is English and of the program; the window says in the user's
/// language what to do and gives the program's words as the cause.
#[test]
fn a_refusal_of_the_program_is_said_in_the_language_of_the_window() {
    let source = "for x in [0, 120]:\n    \
            box(\"leaf %d\" % x, (20, 60, 40), at=(x, 0, 0))\n";
    let mut leaves = Program::new(source);
    leaves.click(10.0, 30.0);
    leaves.shell.press_key(Key::Delete);
    let said = leaves.said();
    let line = leaves.shell.catalog().format(
        "program-edit-refused",
        &std::collections::BTreeMap::from([("cause", String::new())]),
    );
    let (what, _) = line.split_once(':').unwrap();
    assert!(said.starts_with(what), "{said}");
    assert!(said.contains("loop"), "the cause is there: {said}");
    assert_eq!(leaves.source().as_deref(), Some(source));
}
