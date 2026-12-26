//! A mirror of parts and whole groups written into the program that makes them.
use ketchup_application::copies::CopyRoots;
use ketchup_application::program_group_copy::{MirrorPlane, MirroredProgram, mirror_in_program};
use ketchup_application::{DocumentSession, SessionSettings};
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, GroupId, OccurrenceId, RuleProgramSource, Snapshot,
};
use ketchup_program::ProgramModel;
use ketchup_rejection::Rejection;
use std::collections::BTreeSet;

/// A cabinet with a door of its own, both with marks that only keep parts
/// together, and a loose board.
const CABINET: &str = "a = box(\"side\", (10, 200, 300), at=(100, 0, 0), color=(1, 2, 3))\n\
    b = box(\"shelf\", (80, 200, 10), at=(110, 0, 50), grounded=True)\n\
    c = box(\"door\", (90, 10, 300), at=(100, -10, 0))\n\
    d = box(\"knob\", (10, 10, 10), at=(170, -20, 150))\n\
    front = group(\"front\", [c, d], kind=\"logical\")\n\
    group(\"cabinet\", [a, b, front], grounded=True)\n\
    box(\"loose\", (5, 5, 5), at=(500, 0, 0))\n";

const ACROSS_X: MirrorPlane = MirrorPlane {
    point: [0.0; 3],
    normal: [2.0, 0.0, 0.0],
};

fn source(text: &str) -> RuleProgramSource {
    RuleProgramSource {
        file_name: "copy.star".into(),
        source: text.into(),
        overrides: Default::default(),
        variants: Default::default(),
    }
}

fn applied(text: &str) -> (Snapshot, ProgramModel) {
    let mut session = DocumentSession::new(SessionSettings::default());
    let applied = session.apply_rule_program(source(text), false).unwrap();
    (applied.snapshot, applied.model)
}

fn roots(snapshot: &Snapshot, parts: &[&str], groups: &[&str]) -> CopyRoots {
    let part = |name: &&str| -> OccurrenceId {
        let found = snapshot.occurrences().find(|part| part.name() == *name);
        found.unwrap().id()
    };
    let group = |name: &&str| -> GroupId {
        let found = snapshot.groups().find(|group| group.name() == *name);
        found.unwrap().id()
    };
    CopyRoots {
        parts: parts.iter().map(part).collect(),
        groups: groups.iter().map(group).collect(),
    }
}

fn mirror(
    text: &str,
    snapshot: &Snapshot,
    roots: CopyRoots,
    plane: MirrorPlane,
) -> Result<Option<MirroredProgram>, Rejection> {
    mirror_in_program(&source(text), None, snapshot, roots, plane)
}

/// The lines written for `parts` and `groups` of `text`, and what the program
/// then makes in a document.
fn written(text: &str, parts: &[&str], groups: &[&str]) -> (String, Snapshot, ProgramModel) {
    let (snapshot, _) = applied(text);
    let mirrored = mirror(text, &snapshot, roots(&snapshot, parts, groups), ACROSS_X)
        .unwrap()
        .expect("the program makes them all");
    let made = mirrored.program.source.source;
    let lines = made.strip_prefix(text).expect("the lines are added");
    let mut session = DocumentSession::new(SessionSettings::default());
    session.apply_rule_program(source(text), false).unwrap();
    let after = session.apply_rule_program(source(&made), false).unwrap();
    assert_eq!(after.model, mirrored.program.evaluated.model);
    (lines.to_owned(), after.snapshot, after.model)
}

fn parent(snapshot: &Snapshot, part: &str) -> Option<String> {
    let part = snapshot.occurrences().find(|item| item.name() == part)?;
    Some(snapshot.group(part.parent()?)?.name().to_owned())
}

fn assert_x(model: &ProgramModel, part: &str, expected: [f64; 2]) {
    let (min, max) = model.part(part).unwrap().world_bounds();
    assert!(
        (min[0] - expected[0]).abs() < 1.0e-9 && (max[0] - expected[1]).abs() < 1.0e-9,
        "{part}: {min:?} {max:?}"
    );
}

#[test]
fn a_loose_part_gets_one_mirrored_line() {
    let (lines, after, model) = written(CABINET, &["loose"], &[]);
    assert_eq!(
        lines,
        "mirrored(\"loose\", \"loose mirrored\", point=(0, 0, 0), normal=(1, 0, 0))\n"
    );
    assert_x(&model, "loose mirrored", [-505.0, -500.0]);
    assert_x(&model, "loose", [500.0, 505.0]);
    assert_eq!(parent(&after, "loose mirrored"), None);
}

/// R1223og-MV-16: the copy lay outside the group of its original.
#[test]
fn the_copy_of_a_part_in_a_group_lies_in_that_group() {
    let (lines, after, model) = written(CABINET, &["knob", "side"], &[]);
    assert_eq!(
        lines,
        "mirrored(\"side\", \"side mirrored\", point=(0, 0, 0), normal=(1, 0, 0))\n\
         mirrored(\"knob\", \"knob mirrored\", point=(0, 0, 0), normal=(1, 0, 0))\n\
         add_to_group(\"cabinet\", [\"side mirrored\"])\n\
         add_to_group(\"front\", [\"knob mirrored\"])\n"
    );
    assert_eq!(parent(&after, "knob mirrored").as_deref(), Some("front"));
    assert_eq!(parent(&after, "side mirrored").as_deref(), Some("cabinet"));
    assert_x(&model, "side mirrored", [-110.0, -100.0]);
    assert_eq!(after.groups().count(), 2);
}

#[test]
fn a_whole_group_is_a_new_group_of_mirrored_parts() {
    let (lines, after, model) = written(CABINET, &["side"], &["cabinet", "front"]);
    let groups = lines
        .lines()
        .filter(|line| !line.starts_with("mirrored("))
        .collect::<Vec<_>>();
    assert_eq!(
        groups,
        [
            "group(\"front mirrored\", [\"door mirrored\", \"knob mirrored\"], kind=\"logical\")",
            "group(\"cabinet mirrored\", [\"side mirrored\", \"shelf mirrored\", \"front mirrored\"], grounded=True)",
        ]
    );
    assert_eq!(lines.lines().count(), 6);
    assert_eq!(model.parts.len(), 9);
    assert_x(&model, "shelf mirrored", [-190.0, -110.0]);
    assert_x(&model, "knob mirrored", [-180.0, -170.0]);
    let side = after
        .occurrences()
        .find(|part| part.name() == "side mirrored");
    assert_eq!(side.unwrap().color(), Some([1, 2, 3]));
    let group = |name: &str| after.groups().find(|group| group.name() == name).unwrap();
    assert_eq!(group("cabinet mirrored").parent(), None);
    assert_eq!(
        group("front mirrored").parent(),
        Some(group("cabinet mirrored").id())
    );
    assert!(group("front mirrored").logical());
}

#[test]
fn a_group_in_a_group_stays_in_it_and_takes_a_free_name() {
    let text = format!("{CABINET}box(\"front mirrored\", (1, 1, 1), at=(900, 0, 0))\n");
    let (lines, after, _) = written(&text, &[], &["front"]);
    assert!(
        lines.ends_with(
            "group(\"front mirrored 2\", [\"door mirrored\", \"knob mirrored\"], kind=\"logical\")\n\
             add_to_group(\"cabinet\", [\"front mirrored 2\"])\n"
        ),
        "{lines}"
    );
    let copy = after
        .groups()
        .find(|group| group.name() == "front mirrored 2");
    let parent = copy.unwrap().parent().and_then(|id| after.group(id));
    assert_eq!(parent.unwrap().name(), "cabinet");
}

/// Never half a copy: what the program does not make is copied by the document.
#[test]
fn a_group_with_a_member_of_another_kind_is_not_written() {
    let (snapshot, _) = applied(CABINET);
    let with = |commands: Vec<CanonicalCommand>| {
        snapshot
            .preview_batch(&CommandBatch::new(commands))
            .unwrap()
    };
    let cabinet = *roots(&snapshot, &[], &["cabinet"]).groups.first().unwrap();
    let front = *roots(&snapshot, &[], &["front"]).groups.first().unwrap();
    let door = *roots(&snapshot, &["door"], &[]).parts.first().unwrap();
    let drawn = with(vec![CanonicalCommand::CreateOccurrence {
        id: OccurrenceId(90),
        definition_id: snapshot.occurrence(door).unwrap().definition_id(),
        name: "drawn".into(),
        transform: ketchup_model::document::Transform::identity(),
        parent: Some(front),
        tags: BTreeSet::new(),
        visible: true,
    }]);
    let grouped = with(vec![CanonicalCommand::CreateGroup {
        id: GroupId(91),
        name: "by hand".into(),
        transform: ketchup_model::document::Transform::identity(),
        parent: Some(cabinet),
    }]);
    let taken_out = with(vec![CanonicalCommand::SetOccurrenceParent {
        id: door,
        parent: None,
    }]);
    for changed in [&drawn, &grouped, &taken_out] {
        let whole = roots(changed, &[], &["cabinet"]);
        assert!(mirror(CABINET, changed, whole, ACROSS_X).unwrap().is_none());
        // The board beside it is the program's all the same.
        let loose = roots(changed, &["loose"], &[]);
        assert!(mirror(CABINET, changed, loose, ACROSS_X).unwrap().is_some());
    }

    let shared = "a = box(\"a\", (10, 10, 10))\n\
                  k = component(\"k\", [a])\n\
                  i = instance(\"i\", k, at=(50, 0, 0))\n\
                  group(\"both\", [k, i])\n";
    let (snapshot, _) = applied(shared);
    let both = roots(&snapshot, &[], &["both"]);
    assert!(mirror(shared, &snapshot, both, ACROSS_X).unwrap().is_none());
}

#[test]
fn hidden_parts_are_named_for_the_caller_to_hide() {
    let (snapshot, _) = applied(CABINET);
    let knob = *roots(&snapshot, &["knob"], &[]).parts.first().unwrap();
    let hidden = snapshot
        .preview_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetOccurrenceVisibility {
                id: knob,
                visible: false,
            },
        ]))
        .unwrap();
    let whole = roots(&hidden, &[], &["cabinet"]);
    let mirrored = mirror(CABINET, &hidden, whole, ACROSS_X).unwrap().unwrap();
    assert_eq!(
        mirrored.hidden,
        BTreeSet::from(["knob mirrored".to_owned()])
    );
}

#[test]
fn a_mirror_that_cannot_be_made_is_refused() {
    let (snapshot, _) = applied(CABINET);
    let flat = MirrorPlane {
        point: [0.0; 3],
        normal: [0.0; 3],
    };
    let refusal = mirror(CABINET, &snapshot, roots(&snapshot, &["side"], &[]), flat)
        .err()
        .unwrap();
    assert_eq!(refusal.code(), "program_part_mirror");
    assert!(refusal.reason_text().contains("direction"), "{refusal}");
    let gone = CopyRoots {
        parts: BTreeSet::from([OccurrenceId(999)]),
        groups: BTreeSet::new(),
    };
    let refusal = mirror(CABINET, &snapshot, gone, ACROSS_X).err().unwrap();
    assert_eq!(refusal.target_name(), "occurrence:999");
}

#[test]
fn a_mirrored_copy_follows_the_parameter_of_its_original() {
    let text =
        "W = param(\"width\", 100)\na = box(\"a\", (W, 10, 10), at=(W, 0, 0))\ngroup(\"g\", [a])\n";
    let (snapshot, _) = applied(text);
    let mirrored = mirror(text, &snapshot, roots(&snapshot, &["a"], &[]), ACROSS_X)
        .unwrap()
        .unwrap();
    // The copy follows the parameter its original follows.
    let mut wider = mirrored.program.source;
    wider.overrides.insert("width".into(), 200.0);
    let mut session = DocumentSession::new(SessionSettings::default());
    let model = session.apply_rule_program(wider, false).unwrap().model;
    assert_x(&model, "a mirrored", [-400.0, -200.0]);
}

/// The mirror of an inner group joins the outer one after that was declared.
#[test]
fn a_group_is_mirrored_after_a_group_in_it_was() {
    let text = "a = box(\"a\", (10, 10, 10), at=(100, 0, 0))\n\
                b = box(\"b\", (10, 10, 10), at=(200, 0, 0))\n\
                group(\"front\", [a])\n\
                group(\"cabinet\", [b, \"front\"])\n";
    let (lines, ..) = written(text, &[], &["front"]);
    let twice = format!("{text}{lines}");
    let (_, after, model) = written(&twice, &[], &["cabinet"]);
    assert_eq!(model.parts.len(), 6);
    assert_x(&model, "a mirrored mirrored", [100.0, 110.0]);
    let copy = after
        .groups()
        .find(|group| group.name() == "cabinet mirrored");
    let copy = copy.unwrap().id();
    let inside = after.groups().filter(|group| group.parent() == Some(copy));
    assert_eq!(inside.count(), 2);
}
