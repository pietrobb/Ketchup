//! `expect_motion()`: a program's own condition on a motion, settled on the
//! exact solids with every check of the program.
use ketchup_application::{
    DocumentSession, ProgramMotionCheck, SaveOptions, SessionSettings,
    program_isolation::CheckDeadline, verify_rule_program_exact, verify_rule_program_motion,
};
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, OccurrenceId, RuleProgramSource, Transform,
};
use ketchup_program::changes::{Change, ChangeKind, Renames, ReportChanges};
use ketchup_program::{Issue, Report};
use serde_json::Value;
use std::sync::{Arc, atomic::AtomicBool};
use std::time::Duration;

/// A door in front of a cabinet side, turning about its front edge on a hinge
/// that touches both.
const DOOR: &str = r#"
gap=param("gap",2)
side=box("side",(18,500,700),grounded=True)
door=box("door",(600,18,700),at=(0,-18-gap,0))
hinge=box("hinge",(10,gap,40),at=(4,-gap,300))
joint(side,door,kind="motion",name="swing",motion=rotate_motion((0,0,1),-110,0,pivot=(0,-18-gap,0)))
"#;
const TWO_MM: &str = "expect_motion('swing',clearance=2,ignore=[hinge])\n";

fn program(source: String) -> RuleProgramSource {
    RuleProgramSource {
        variants: Default::default(),
        file_name: "door.star".into(),
        source,
        overrides: Default::default(),
    }
}

/// The report of the program the session holds now, settled on the exact solids.
fn settled(session: &DocumentSession) -> (Report, Value) {
    let held = session.rule_program().expect("a program owns the document");
    let (evaluated, mut report) =
        ketchup_program::run(&held.file_name, &held.source, &held.overrides).unwrap();
    assert!(
        report.issues.iter().any(|i| i.kind == "motion_unverified"),
        "without the solids no motion is verified: {:?}",
        report.issues
    );
    let exact = verify_rule_program_exact(
        &session.snapshot(),
        &evaluated.model,
        &mut report,
        session.container_data(),
        None,
        CheckDeadline::after(Duration::from_secs(600)),
        Arc::new(AtomicBool::new(false)),
    )
    .expect("a motion condition asks for the exact check");
    (report, exact["motions"].clone())
}

/// What the exact check says about the motions of the program held now.
fn checked(session: &DocumentSession) -> (Vec<Issue>, Value) {
    let (report, motions) = settled(session);
    let issues = (report.issues.into_iter())
        .filter(|issue| issue.kind.starts_with("motion_"))
        .collect();
    (issues, motions)
}

/// The settled report of `source`.
fn report_of(source: &str) -> Report {
    let mut session = DocumentSession::new(SessionSettings::default());
    session
        .apply_rule_program(program(source.to_owned()), false)
        .unwrap();
    settled(&session).0
}

/// What the edit from one settled report to the other did to `kind`: the last
/// part of each row and how it changed.
fn changes_of(kind: &str, before: &Report, after: &Report) -> Vec<(String, ChangeKind)> {
    let changes = ReportChanges::between(before, &Renames::new(), after);
    assert_eq!(changes.incomplete, Vec::<&str>::new());
    let row = |change: &Change| (change.parts.last().unwrap().clone(), change.change);
    (changes.issues.iter())
        .filter(|change| change.about == kind)
        .map(row)
        .collect()
}

fn check(source: String) -> (Vec<Issue>, Value) {
    let mut session = DocumentSession::new(SessionSettings::default());
    session.apply_rule_program(program(source), false).unwrap();
    checked(&session)
}

#[test]
fn a_door_that_keeps_two_mm_over_its_whole_swing_passes_and_names_what_was_ignored() {
    let _turn = crate::integration_support::file_turn();
    let (issues, motions) = check(format!("{DOOR}{TWO_MM}"));
    assert!(issues.is_empty(), "{issues:?} {motions}");
    assert_eq!(motions[0]["state"], "passed", "{motions}");
    assert_eq!(
        motions[0]["requested_interval"],
        serde_json::json!([-110., 0.])
    );
    assert_eq!(motions[0]["ignored_parts"], serde_json::json!(["hinge"]));
}

#[test]
fn a_gap_under_the_limit_is_an_error_with_the_measured_and_required_distance() {
    let _turn = crate::integration_support::file_turn();
    let source = format!("{DOOR}{TWO_MM}").replace("\"gap\",2", "\"gap\",1.5");
    let (issues, motions) = check(source);
    assert_eq!(issues.len(), 1, "{issues:?} {motions}");
    let issue = &issues[0];
    assert_eq!(issue.kind, "motion_blocked");
    assert_eq!(issue.parts, ["door", "side"]);
    assert!(
        issue.message.contains("door comes within 1.5 mm of side"),
        "{issue:?}"
    );
    assert!(
        issue
            .message
            .contains("at least 2 mm from -110 to 0 degrees"),
        "{issue:?}"
    );
    assert_eq!(
        serde_json::json!(issue.measured),
        serde_json::json!({"value": 1.5, "unit": "mm",
            "required": {"comparison": ">=", "value": 2.0}})
    );
    let (min, max) = issue.where_mm.expect("the place is named");
    assert!(
        (min[1] + 1.5).abs() < 1e-6 && max[1].abs() < 1e-6,
        "{issue:?}"
    );
    assert!(issue.hint.contains("ignore="), "{issue:?}");
}

#[test]
fn an_edit_that_blocks_the_door_is_reported_and_undo_redo_and_reopening_keep_the_condition() {
    let _turn = crate::integration_support::file_turn();
    let free = format!("{DOOR}{TWO_MM}");
    let blocked = format!("{free}box('post',(50,50,700),at=(300,-420,0),grounded=True)\n");
    let mut session = DocumentSession::new(SessionSettings::default());
    session.apply_rule_program(program(free), false).unwrap();
    assert!(checked(&session).0.is_empty());
    session.apply_rule_program(program(blocked), false).unwrap();
    let assert_blocked = |session: &DocumentSession| {
        let (issues, motions) = checked(session);
        assert_eq!(issues.len(), 1, "{issues:?} {motions}");
        assert_eq!(issues[0].kind, "motion_blocked");
        assert_eq!(issues[0].parts, ["door", "post"]);
        // The door passes the post at about -45 degrees, clear at both ends.
        let at = motions[0]["pairs"][0]["issues"][0]["position"]
            .as_f64()
            .unwrap();
        assert!((-70.0..-30.0).contains(&at), "{motions}");
    };
    assert_blocked(&session);
    session.undo().unwrap();
    assert!(checked(&session).0.is_empty());
    session.redo().unwrap();
    assert_blocked(&session);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("door.ketchup");
    session
        .save(&path, SaveOptions { overwrite: false })
        .unwrap();
    drop(session);
    let reopened = DocumentSession::open(&path, SessionSettings::default()).unwrap();
    assert_blocked(&reopened);
}

#[test]
fn a_hinge_not_ignored_blocks_and_a_door_of_unknown_reach_is_unverified() {
    let _turn = crate::integration_support::file_turn();
    let (issues, _) = check(format!("{DOOR}expect_motion('swing',clearance=2)\n"));
    assert!(
        issues
            .iter()
            .any(|i| i.kind == "motion_blocked" && i.parts == ["door", "hinge"]),
        "{issues:?}"
    );
    // A shell may grow a solid, so nothing bounds the door between two poses.
    let (issues, motions) = check(format!(
        "{DOOR}shell(door,thickness=2,open=['y-'])\n{TWO_MM}"
    ));
    assert_eq!(issues.len(), 1, "{issues:?} {motions}");
    assert_eq!(issues[0].kind, "motion_unverified");
    assert!(
        issues[0].message.contains("uncertified_motion_envelope"),
        "{issues:?}"
    );
    assert_eq!(motions[0]["state"], "incomplete", "{motions}");
}

#[test]
fn a_drawer_may_slide_on_its_runner_but_not_through_a_stop() {
    let _turn = crate::integration_support::file_turn();
    let drawer = "runner=box('runner',(40,900,20),grounded=True)\ndrawer=box('drawer',(400,450,150),at=(0,0,20))\njoint(runner,drawer,kind='motion',name='pull',motion=slide((0,1,0),0,400))\nexpect_motion('pull')\n";
    let (issues, motions) = check(drawer.to_owned());
    assert!(issues.is_empty(), "{issues:?} {motions}");
    let (issues, motions) = check(format!(
        "{drawer}box('stop',(30,30,300),at=(200,600,0),grounded=True)\n"
    ));
    assert_eq!(issues.len(), 1, "{issues:?} {motions}");
    assert!(
        issues[0].message.contains("drawer runs into stop"),
        "{issues:?}"
    );
}

#[test]
fn every_copy_of_a_cabinet_is_held_to_the_condition_where_it_stands() {
    let _turn = crate::integration_support::file_turn();
    let (issues, motions) = check(format!(
        "{DOOR}{TWO_MM}c=component('cabinet',[side,door,hinge])\ninstance('second',c,at=(2000,0,0))\nbox('column',(50,50,700),at=(2300,-420,0),grounded=True)\n"
    ));
    assert_eq!(motions.as_array().unwrap().len(), 2, "{motions}");
    assert_eq!(motions[0]["state"], "passed", "{motions}");
    assert_eq!(motions[1]["motion"], "second/swing");
    assert_eq!(
        motions[1]["ignored_parts"],
        serde_json::json!(["second/hinge"])
    );
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].parts, ["second/door", "column"]);
}

/// Shows or hides the layer `tag` as the layer panel does; the program stays.
fn show_layer(session: &mut DocumentSession, tag: &str, visible: bool) {
    let id = (session.snapshot().tags())
        .find(|item| item.name() == tag)
        .expect("the program tags a part with it")
        .id();
    let batch = CommandBatch::new(vec![CanonicalCommand::SetTagVisibility { id, visible }]);
    let proposal = session.plan_commands(batch).unwrap();
    session.apply_proposal(&proposal).unwrap();
}

/// Review run 1747: with the layer of the post hidden, the door that hits it
/// passed and nothing named the post.
#[test]
fn hiding_a_layer_does_not_change_whether_the_door_is_free() {
    let _turn = crate::integration_support::file_turn();
    let post = "box('post',(50,50,700),at=(300,-420,0),grounded=True,tags=['site'])\n";
    let mut session = DocumentSession::new(SessionSettings::default());
    session
        .apply_rule_program(program(format!("{DOOR}{TWO_MM}{post}")), false)
        .unwrap();
    for visible in [true, false, true] {
        show_layer(&mut session, "site", visible);
        let (issues, motions) = checked(&session);
        assert_eq!(issues.len(), 1, "shown {visible}: {issues:?} {motions}");
        assert_eq!(issues[0].kind, "motion_blocked");
        assert_eq!(issues[0].parts, ["door", "post"]);
        // Nobody sees what is in the way, so the message says why.
        assert_eq!(
            issues[0].message.contains("post (hidden)"),
            !visible,
            "{issues:?}"
        );
    }
}

/// A moving group is checked whole: the shown door is free, its hidden handle
/// is not.
#[test]
fn a_hidden_member_of_a_moving_group_is_checked_with_it() {
    let _turn = crate::integration_support::file_turn();
    let leaf = DOOR.replace(
        "joint(side,door,",
        "handle=box('handle',(20,60,100),at=(500,-80-gap,300),tags=['fittings'])\nleaf=group('leaf',[door,handle])\njoint(side,leaf,",
    );
    // 35 mm in front of the open door, where the handle comes to stand.
    let stop = "box('stop',(20,20,100),at=(-230,-495,300),grounded=True)\n";
    let mut session = DocumentSession::new(SessionSettings::default());
    session
        .apply_rule_program(program(format!("{leaf}{TWO_MM}{stop}")), false)
        .unwrap();
    for visible in [true, false] {
        show_layer(&mut session, "fittings", visible);
        let (issues, motions) = checked(&session);
        assert_eq!(issues.len(), 1, "shown {visible}: {issues:?} {motions}");
        assert_eq!(issues[0].kind, "motion_blocked");
        assert_eq!(issues[0].parts, ["handle", "stop"], "{motions}");
    }
}

/// Review run 1749: the door was blocked by its own concept version, although
/// `alternatives()` says that only one of the two is made.
#[test]
fn a_door_is_not_blocked_by_its_own_concept_version_but_still_by_a_post() {
    let _turn = crate::integration_support::file_turn();
    let door = DOOR.replace(
        "at=(0,-18-gap,0))\nhinge",
        "at=(0,-18-gap,0),tags=['construction'])\nhinge",
    );
    assert_ne!(door, DOOR);
    let concept = "box('door concept',(600,18,700),at=(0,-18-gap,0),tags=['concept'])\nalternatives(['concept','construction'])\n";
    let post = "box('post',(50,50,700),at=(300,-420,0),grounded=True)\n";
    for blocked in [false, true] {
        let post = if blocked { post } else { "" };
        let mut session = DocumentSession::new(SessionSettings::default());
        session
            .apply_rule_program(program(format!("{door}{concept}{TWO_MM}{post}")), false)
            .unwrap();
        for visible in [true, false] {
            show_layer(&mut session, "concept", visible);
            let (issues, motions) = checked(&session);
            let at = format!("post {blocked}, concept shown {visible}: {issues:?} {motions}");
            let parts: Vec<_> = issues.iter().map(|issue| issue.parts.clone()).collect();
            let expected = if blocked {
                vec![["door", "post"]]
            } else {
                vec![]
            };
            assert_eq!(parts, expected, "{at}");
            let state = if blocked { "failed" } else { "passed" };
            assert_eq!(motions[0]["state"], state, "{at}");
            assert_eq!(
                motions[0]["alternatives_not_checked"],
                serde_json::json!([["door", "door concept"]]),
                "{at}"
            );
            // The one-off check of the same motion has no ignore=, so the hinge
            // and the side it touches fail it; the concept version must not.
            let held = session.rule_program().unwrap();
            let (evaluated, report) =
                ketchup_program::run(&held.file_name, &held.source, &held.overrides).unwrap();
            assert!(
                report.issues.iter().all(|issue| issue.kind != "collision"),
                "{:?}",
                report.issues
            );
            let once = verify_rule_program_motion(
                &session.snapshot(),
                &evaluated.model,
                &ProgramMotionCheck {
                    name: "swing".into(),
                    from: -110.,
                    to: 0.,
                },
                None,
                Duration::from_secs(600),
                Arc::new(AtomicBool::new(false)),
            );
            let pairs = once["pairs"].as_array().unwrap();
            assert!(!pairs.is_empty(), "{once}");
            assert!(
                pairs
                    .iter()
                    .all(|pair| pair["obstacle"]["name"] != "door concept"),
                "{once}"
            );
            assert_eq!(
                once["alternatives_not_checked"], motions[0]["alternatives_not_checked"],
                "{once}"
            );
        }
    }
}

/// What is not there can be said in the program; hidden geometry the program
/// did not make cannot be named in it, so it is left out and listed.
#[test]
fn a_hidden_part_left_unchecked_and_foreign_hidden_geometry_are_named() {
    let _turn = crate::integration_support::file_turn();
    let post = "post=box('post',(50,50,700),at=(300,-420,0),grounded=True,tags=['site'])\n";
    let ignored = TWO_MM.replace("[hinge]", "[hinge],unchecked=[post]");
    let mut session = DocumentSession::new(SessionSettings::default());
    session
        .apply_rule_program(program(format!("{DOOR}{post}{ignored}")), false)
        .unwrap();
    show_layer(&mut session, "site", false);
    let (issues, motions) = checked(&session);
    assert!(issues.is_empty(), "{issues:?} {motions}");
    assert_eq!(motions[0]["state"], "passed", "{motions}");
    assert_eq!(motions[0]["unchecked_parts"], serde_json::json!(["post"]));
    assert_eq!(motions[0]["hidden_outside_program"], serde_json::json!([]));

    let mut session = DocumentSession::new(SessionSettings::default());
    session
        .apply_rule_program(program(format!("{DOOR}{TWO_MM}")), false)
        .unwrap();
    let source = session.rule_program().unwrap().clone();
    let snapshot = session.snapshot();
    let side = (snapshot.occurrences())
        .find(|part| part.name() == "side")
        .unwrap();
    for (id, name, visible) in [(900, "old side", false), (901, "crate", true)] {
        let batch = CommandBatch::new(vec![CanonicalCommand::CreateOccurrence {
            id: OccurrenceId(id),
            definition_id: side.definition_id(),
            name: name.into(),
            transform: Transform::from_translation(300., -620., 0.).unwrap(),
            parent: None,
            tags: Default::default(),
            visible,
        }]);
        session
            .apply_rule_commands_with_source(batch, source.clone())
            .unwrap();
        let (issues, motions) = checked(&session);
        assert_eq!(
            motions[0]["hidden_outside_program"],
            serde_json::json!(["old side"])
        );
        let state = if visible { "failed" } else { "passed" };
        assert_eq!(motions[0]["state"], state, "{name}: {issues:?} {motions}");
    }
}

/// Review run 1800: of 17 parts in the way 16 were listed and nothing said that
/// one was missing, so clearing one of them read as an edit that blocked it.
#[test]
fn every_part_in_the_way_is_listed_and_an_edit_is_blamed_for_none_of_the_others() {
    let _turn = crate::integration_support::file_turn();
    let pegs = |count: usize, away: bool| {
        report_of(&format!(
            "base=box('base',(400,50,100),at=(0,-200,0),grounded=True)
drawer=box('drawer',(400,100,100))
for i in range({count}):
    box('p'+str(i),(10,10,100),at=(5+22*i,{} if i==0 else 250,0),grounded=True)
joint(base,drawer,kind='motion',name='pull',motion=slide((0,1,0),0,400))
expect_motion('pull')
",
            if away { 2000 } else { 250 }
        ))
    };
    for count in [16, 17] {
        let [before, after] = [false, true].map(|away| pegs(count, away));
        for (report, listed) in [(&before, count), (&after, count - 1)] {
            let blocking = (report.issues.iter())
                .filter(|issue| issue.kind == "motion_blocked")
                .map(|issue| issue.parts[1].as_str())
                .collect::<std::collections::BTreeSet<_>>();
            assert_eq!(blocking.len(), listed, "{count}: {blocking:?}");
        }
        let p0 = |change| vec![("p0".to_owned(), change)];
        for (one, other, change) in [
            (&before, &after, ChangeKind::Removed),
            (&after, &before, ChangeKind::Added),
        ] {
            assert_eq!(changes_of("motion_blocked", one, other), p0(change));
        }
    }
}

/// A door hits one post while nobody knows whether it clears the other: both are
/// told, so an edit that lets the second be measured is not blamed for it.
#[test]
fn a_blocked_motion_says_what_else_about_it_is_open() {
    let _turn = crate::integration_support::file_turn();
    // The door is measured at -55 degrees, where it meets the first post, and
    // not between that and closed, where it meets the second.
    let posts = "box('hit',(50,50,700),at=(230,-420,0),grounded=True)
box('open',(50,50,700),at=(480,-260,0),grounded=True)
";
    let shell = "shell(door,thickness=2,open=['y-'])\n";
    let known = report_of(&format!("{DOOR}{TWO_MM}{posts}"));
    let unknown = report_of(&format!("{DOOR}{shell}{TWO_MM}{posts}"));
    let motion = |report: &Report| {
        (report.issues.iter())
            .filter(|issue| issue.kind.starts_with("motion_"))
            .map(|issue| (issue.kind, issue.parts[1].clone()))
            .collect::<Vec<_>>()
    };
    let both = [("motion_blocked", "hit"), ("motion_blocked", "open")];
    assert_eq!(
        motion(&known),
        both.map(|(kind, part)| (kind, part.to_owned()))
    );
    let told = motion(&unknown);
    assert_eq!(told[0], ("motion_blocked", "hit".to_owned()), "{told:?}");
    assert_eq!(
        told.iter().map(|(kind, _)| *kind).collect::<Vec<_>>(),
        ["motion_blocked", "motion_unverified"],
        "{:?}",
        unknown.issues
    );
    for (one, other) in [(&known, &unknown), (&unknown, &known)] {
        assert_eq!(
            changes_of("motion_blocked", one, other)
                .into_iter()
                .filter(|(part, _)| part == "open")
                .collect::<Vec<_>>(),
            [("open".to_owned(), ChangeKind::NotComparable)]
        );
    }

    // Open alike before and after: a post moved into the way at -55 degrees may
    // have been in it, while one that was not there was not.
    let source = format!("{DOOR}{shell}{TWO_MM}{posts}");
    let moved = report_of(&source.replace("(480,-260,0)", "(290,-460,0)"));
    let third = "box('new',(50,50,700),at=(290,-460,0),grounded=True)\n";
    let added = report_of(&format!("{source}{third}"));
    for (after, part, change) in [
        (&moved, "open", ChangeKind::NotComparable),
        (&added, "new", ChangeKind::Added),
    ] {
        assert_eq!(
            changes_of("motion_blocked", &unknown, after),
            [(part.to_owned(), change)],
            "{:?}",
            after.issues
        );
    }
}

/// A drawer on a runner with a knob screwed to its side, past a post that the
/// drawer clears by 5 mm and the knob does not.
const KNOB: &str = r#"
runner=box("runner",(40,900,20),grounded=True)
drawer=box("drawer",(400,450,150),at=(0,0,20))
knob=box("knob",(30,30,30),at=(400,410,80))
joint(drawer,knob,kind="screw",name="knob screw")
box("post",(20,30,300),at=(405,600,0),grounded=True)
"#;
const PULL: &str = "motion=slide((0,1,0),0,400))\n";

/// Review run 1883: the knob screwed to the drawer was left standing when the
/// drawer was pulled, and the motion passed.
#[test]
fn a_part_fastened_to_the_moving_one_but_not_moving_with_it_leaves_the_motion_open() {
    let _turn = crate::integration_support::file_turn();
    let alone = format!("{KNOB}joint(runner,drawer,kind='motion',name='pull',{PULL}");
    let (issues, motions) = check(format!("{alone}expect_motion('pull')\n"));
    assert_eq!(motions[0]["state"], "incomplete", "{issues:?} {motions}");
    assert_eq!(issues.len(), 1, "{issues:?} {motions}");
    assert_eq!(issues[0].kind, "motion_unverified");
    assert_eq!(issues[0].parts, ["knob"]);
    assert!(issues[0].message.contains("knob screw"), "{issues:?}");

    // The one-off check of the same motion says so too.
    let mut session = DocumentSession::new(SessionSettings::default());
    session
        .apply_rule_program(program(alone.clone()), false)
        .unwrap();
    let held = session.rule_program().unwrap();
    let (evaluated, _) =
        ketchup_program::run(&held.file_name, &held.source, &held.overrides).unwrap();
    let once = verify_rule_program_motion(
        &session.snapshot(),
        &evaluated.model,
        &ProgramMotionCheck {
            name: "pull".into(),
            from: 0.,
            to: 400.,
        },
        None,
        Duration::from_secs(600),
        Arc::new(AtomicBool::new(false)),
    );
    let left = &once["not_evaluated"][0];
    assert_eq!(left["part"], "knob", "{once}");
    assert_eq!(left["joint"], "knob screw", "{once}");
    assert_eq!(once["complete"], false, "{once}");

    let (issues, motions) = check(format!("{alone}expect_motion('pull',unchecked=[knob])\n"));
    assert!(issues.is_empty(), "{issues:?} {motions}");
    assert_eq!(motions[0]["state"], "passed", "{motions}");

    let (issues, motions) = check(format!(
        "{KNOB}front=group('front',[drawer,knob])\njoint(runner,front,kind='motion',name='pull',{PULL}expect_motion('pull')\n"
    ));
    assert_eq!(issues.len(), 1, "{issues:?} {motions}");
    assert_eq!(issues[0].kind, "motion_blocked");
    assert_eq!(issues[0].parts, ["knob", "post"]);
}

/// What is fastened to the standing side too, such as a hinge, stands with it.
#[test]
fn a_part_fastened_to_both_sides_of_a_motion_or_sliding_on_it_does_not_leave_it_open() {
    let _turn = crate::integration_support::file_turn();
    let hinged = "joint(door,hinge,kind='screw')\njoint(hinge,side,kind='screw')\n";
    let (issues, motions) = check(format!("{DOOR}{hinged}{TWO_MM}"));
    assert!(issues.is_empty(), "{issues:?} {motions}");
    assert_eq!(motions[0]["state"], "passed", "{motions}");

    let slides = "runner=box('runner',(40,900,20))\ndrawer=box('drawer',(400,450,150),at=(0,0,20))\nbase=box('base',(400,900,20),at=(0,0,-20),grounded=True)\njoint(runner,drawer,kind='drawer runner')\njoint(base,runner,kind='screw')\njoint(base,drawer,kind='motion',name='pull',motion=slide((0,1,0),0,400))\nexpect_motion('pull')\n";
    let (issues, motions) = check(slides.to_owned());
    assert!(issues.is_empty(), "{issues:?} {motions}");
    assert_eq!(motions[0]["state"], "passed", "{motions}");
}

/// Review run 1887: a part listed in `ignore=` was not checked at all, so a drawer
/// that ran through a stop in its runner group passed.
#[test]
fn a_part_that_may_touch_the_moving_one_may_not_be_run_into() {
    let _turn = crate::integration_support::file_turn();
    let drawer = |stop: &str, condition: &str| {
        check(format!(
            "runner=box('runner',(40,900,20),grounded=True)\nstop=box('stop',(40,30,60),at=(0,600,{stop}),grounded=True)\nrails=group('rails',[runner,stop])\ndrawer=box('drawer',(400,450,150),at=(0,0,20))\njoint(runner,drawer,kind='motion',name='pull',motion=slide((0,1,0),0,400))\nexpect_motion('pull',clearance=2,{condition})\n"
        ))
    };
    let (issues, motions) = drawer("20", "ignore=[rails]");
    assert_eq!(motions[0]["state"], "failed", "{motions}");
    assert_eq!(issues.len(), 1, "{issues:?} {motions}");
    assert_eq!(issues[0].kind, "motion_blocked");
    assert_eq!(issues[0].parts, ["drawer", "stop"]);
    assert!(
        (issues[0].message).contains("drawer runs into stop, sharing 72000 mm\u{b3}")
            && issues[0].message.contains("required: no collision"),
        "{issues:?}"
    );
    assert!(issues[0].hint.contains("unchecked="), "{issues:?}");

    // Under the drawer the stop and the runner touch it, nearer than the 2 mm.
    let (issues, motions) = drawer("-40", "ignore=[rails]");
    assert!(issues.is_empty(), "{issues:?} {motions}");
    assert_eq!(motions[0]["state"], "passed", "{motions}");
    assert_eq!(motions[0]["touching_not_proven"], serde_json::json!([]));

    // Left out on purpose, and named.
    let (issues, motions) = drawer("20", "ignore=[runner],unchecked=[stop]");
    assert!(issues.is_empty(), "{issues:?} {motions}");
    assert_eq!(motions[0]["state"], "passed", "{motions}");
    assert_eq!(motions[0]["unchecked_parts"], serde_json::json!(["stop"]));
}

/// Review run 1895: a part let into the moving one was excused for the whole travel, so
/// a drawer let 1 mm into its runner ran through the stop on it and passed.
#[test]
fn what_is_let_into_the_moving_part_may_not_be_run_into_elsewhere() {
    let _turn = crate::integration_support::file_turn();
    let drawer = |height: u32, stop_y: u32| {
        check(format!(
            "rail=box('rail',(40,900,{height}),grounded=True)\nstop=box('stop',(40,30,60),at=(0,{stop_y},20))\nrunner=union(rail,stop,name='with stop')\ndrawer=box('drawer',(400,450,150),at=(0,0,20))\njoint(runner,drawer,kind='motion',name='pull',motion=slide((0,1,0),0,400))\nexpect_motion('pull',clearance=2,ignore=[runner])\n"
        ))
    };
    let (issues, motions) = drawer(20, 600);
    assert_eq!(issues.len(), 1, "{issues:?} {motions}");
    assert_eq!(issues[0].kind, "motion_blocked");

    let (issues, motions) = drawer(21, 600);
    assert_eq!(motions[0]["state"], "failed", "{motions}");
    assert_eq!(issues.len(), 1, "{issues:?} {motions}");
    assert_eq!(issues[0].kind, "motion_blocked");
    assert_eq!(issues[0].parts, ["drawer", "rail"]);
    // The stop starts 150 mm ahead: 12.5 mm into it, besides the layer let in.
    assert!(
        (issues[0].message)
            .contains("sharing 47500 mm\u{b3} (18000 mm\u{b3} as modelled), at least 29500 mm\u{b3} of it elsewhere, at 162.5 mm"),
        "{issues:?}"
    );
    assert!(issues[0].where_mm.is_some(), "{issues:?}");

    // Out of reach of the whole travel, only the layer let in is left, and named.
    let (issues, motions) = drawer(21, 860);
    assert!(issues.is_empty(), "{issues:?} {motions}");
    assert_eq!(motions[0]["state"], "passed", "{motions}");
    let open = &motions[0]["touching_not_proven"];
    assert_eq!(open[0]["reason"], "overlaps_as_modelled", "{motions}");
    assert_eq!(open[0]["checked_pose_count"], 33, "{motions}");

    // A catch leaves the drawer before a smaller part of the same piece is run into.
    let (issues, motions) = check(
        "foot=box('foot',(40,900,20),grounded=True)\ncatch=box('catch',(40,30,11),at=(0,-20,20))\npin=box('pin',(10,10,11),at=(0,600,20))\nlow=union(foot,catch)\nlow=union(low,pin)\ndrawer=box('drawer',(400,450,150),at=(0,0,30))\njoint(low,drawer,kind='motion',name='pull',motion=slide((0,1,0),0,400))\nexpect_motion('pull',clearance=2,ignore=[low])\n".to_owned(),
    );
    assert_eq!(issues.len(), 1, "{issues:?} {motions}");
    assert_eq!(issues[0].kind, "motion_blocked");
    assert!(
        issues[0].message.contains(
            "sharing 100 mm\u{b3} (400 mm\u{b3} as modelled), at least 100 mm\u{b3} of it elsewhere,"
        ),
        "{issues:?}"
    );

    // A lever turns on a round pin through it: the volume they share stays as it is.
    let (issues, motions) = check(
        "pin=revolve('pin',profile=[(0,0),(5,0),(5,40),(0,40)],axis=[(0,0),(0,1)],grounded=True)\nplace(pin,origin=(0,0,0),z=(0,-1,0),x=(1,0,0))\nlever=box('lever',(120,20,10),at=(-10,-10,15))\njoint(pin,lever,kind='motion',name='turn',motion=rotate_motion((0,0,1),-90,90,pivot=(0,0,0)))\nexpect_motion('turn',clearance=2,ignore=[pin])\n".to_owned(),
    );
    assert!(issues.is_empty(), "{issues:?} {motions}");
    let open = &motions[0]["touching_not_proven"];
    assert_eq!(open[0]["reason"], "overlaps_as_modelled", "{motions}");
}

/// A door turning on what it touches is measured at poses; hardware let into it shares
/// volume with it where it is modelled. Both are named, neither blocks the door.
#[test]
fn what_is_not_proven_of_a_hinge_is_named() {
    let _turn = crate::integration_support::file_turn();
    let let_in = DOOR.replace(
        "(10,gap,40),at=(4,-gap,300)",
        "(10,gap+10,40),at=(4,-gap-10,300)",
    );
    assert_ne!(let_in, DOOR);
    for (door, reason) in [
        (DOOR, "contact_measured_at_poses_only"),
        (let_in.as_str(), "overlaps_as_modelled"),
    ] {
        let (issues, motions) = check(format!("{door}{TWO_MM}"));
        assert!(issues.is_empty(), "{issues:?} {motions}");
        assert_eq!(motions[0]["state"], "passed", "{motions}");
        let open = motions[0]["touching_not_proven"].as_array().unwrap();
        assert_eq!(open.len(), 1, "{motions}");
        assert_eq!(open[0]["reason"], reason, "{motions}");
        assert_eq!(open[0]["obstacle"]["name"], "hinge");
        assert!(open[0]["checked_pose_count"].as_u64().unwrap() <= 33);
    }
    // Clear of the door as modelled, the arm is run into while it opens.
    let arm = "arm=box('arm',(10,60,40),at=(300,-300,300),grounded=True)\n";
    let (issues, motions) = check(format!(
        "{DOOR}{arm}{}",
        TWO_MM.replace("[hinge]", "[hinge,arm]")
    ));
    assert_eq!(issues.len(), 1, "{issues:?} {motions}");
    assert_eq!(issues[0].parts, ["door", "arm"]);
}

/// Review run 1897: leaving what it was let into, a drawer shared ever less volume with its
/// runner, so the pin it ran into on the way did not show in the sum and the motion passed.
#[test]
fn a_part_leaving_what_it_is_let_into_may_not_run_into_the_rest_of_it() {
    let _turn = crate::integration_support::file_turn();
    let layer = "layer=box('layer',(40,450,1),at=(0,0,20))\nlow=union(low,layer)\n";
    let pin = "pin=box('pin',(10,10,3),at=(0,600,20))\nlow=union(low,pin)\n";
    let drawer = |on_foot: &str| {
        check(format!(
            "foot=box('foot',(40,900,20),grounded=True)\nlow=foot\n{on_foot}drawer=box('drawer',(400,450,150),at=(0,0,20))\njoint(low,drawer,kind='motion',name='pull',motion=slide((0,1,0),0,400))\nexpect_motion('pull',clearance=2,ignore=[low])\n"
        ))
    };
    let blocked = |on_foot: &str, message: &str| {
        let (issues, motions) = drawer(on_foot);
        assert_eq!(motions[0]["state"], "failed", "{motions}");
        assert_eq!(issues.len(), 1, "{issues:?} {motions}");
        assert_eq!(issues[0].kind, "motion_blocked");
        assert!(issues[0].message.contains(message), "{issues:?}");
        issues[0].where_mm.expect("where it runs into it")
    };
    let passes = |on_foot: &str| {
        let (issues, motions) = drawer(on_foot);
        assert!(issues.is_empty(), "{issues:?} {motions}");
        assert_eq!(motions[0]["state"], "passed", "{motions}");
        let open = &motions[0]["touching_not_proven"];
        assert_eq!(open[0]["reason"], "overlaps_as_modelled", "{motions}");
    };
    blocked(pin, "sharing 300 mm\u{b3},");
    passes(layer);
    // Of the 300 mm3 of the pin, 100 pass where the drawer had the layer.
    let place = blocked(
        &format!("{layer}{pin}"),
        "sharing 11800 mm\u{b3} (18000 mm\u{b3} as modelled), at least 200 mm\u{b3} of it elsewhere, at 162.5 mm",
    );
    assert!(place.0[1] <= 600.0 && place.1[1] >= 610.0, "{place:?}");

    // Wholly inside the drawer as modelled, nothing of the peg is left to run into.
    passes("peg=box('peg',(10,10,30),at=(20,200,20))\nlow=group('low',[low,peg])\n");
    // The drawer front goes deeper into a stop than it is let into it.
    blocked(
        "stop=box('stop',(40,30,60),at=(0,445,20))\nlow=union(low,stop)\n",
        "(12000 mm\u{b3} as modelled)",
    );
}

/// Review run 1928: an edit that only took the condition away, or let it look at
/// less, read as one that cleared the way.
#[test]
fn a_blocked_motion_no_longer_checked_is_not_told_as_cleared() {
    let _turn = crate::integration_support::file_turn();
    const POST: &str = "post=box('post',(50,50,700),at=(300,-420,0),grounded=True)\n";
    let with = |condition: &str| format!("{DOOR}{POST}{condition}");
    let blocked = report_of(&with(TWO_MM));
    let rows = |before: &Report, after: &Report| {
        let changes = ReportChanges::between(before, &Renames::new(), after);
        (changes.issues.into_iter())
            .filter(|change| change.about == "motion_blocked")
            .map(|change| (change.change, [change.before, change.after]))
            .collect::<Vec<_>>()
    };
    fn text(side: &Option<Value>) -> &str {
        side.as_ref().map_or("", |side| side.as_str().unwrap())
    }

    // The post is where it was; what looked at it is not.
    let unstated = |source: &str| {
        ketchup_program::run("door.star", source, &Default::default())
            .unwrap()
            .1
    };
    for (what, after, why) in [
        ("deleted", unstated(&with("")), "no expect_motion() covers"),
        (
            "narrowed",
            report_of(&with(
                "expect_motion('swing',start=-10,clearance=2,ignore=[hinge])\n",
            )),
            "from -110 to 0 degrees",
        ),
        (
            "left out",
            report_of(&with(
                "expect_motion('swing',clearance=2,ignore=[hinge],unchecked=[post])\n",
            )),
            "post is in unchecked=",
        ),
    ] {
        for (before, now, unread) in [(&blocked, &after, 1), (&after, &blocked, 0)] {
            let told = rows(before, now);
            assert_eq!(told.len(), 1, "{what}: {told:#?}");
            assert_eq!(told[0].0, ChangeKind::NotComparable, "{what}: {told:#?}");
            let [open, found] = [unread, 1 - unread].map(|side| text(&told[0].1[side]));
            assert!(
                open.starts_with("not checked: ") && open.contains(why),
                "{what}: {told:#?}"
            );
            assert!(found.contains("runs into post"), "{what}: {told:#?}");
        }
    }

    // Under another name, or in two halves, the condition is still the same.
    let halves = "expect_motion('swing',end=-20,clearance=2,ignore=[hinge],name='open')
expect_motion('swing',start=-20,clearance=2,ignore=[hinge],name='close')
";
    let named = report_of(&with(&TWO_MM.replace(")\n", ",name='door free')\n")));
    for after in [&named, &report_of(&with(halves))] {
        for (change, sides) in rows(&blocked, after) {
            assert_eq!(change, ChangeKind::NotComparable, "{sides:#?}");
            assert!(
                sides
                    .iter()
                    .all(|side| text(side).contains("runs into post"))
            );
        }
    }

    // What the edit did clear is told as cleared: the post went, or moved out of
    // the way, or the door no longer turns so far.
    let gone = report_of(&format!("{DOOR}{TWO_MM}"));
    let moved = with(TWO_MM).replace("at=(300,-420,0)", "at=(300,-1420,0)");
    let short = with(TWO_MM).replace("-110,0,", "-10,0,");
    let split = with(halves).replace("at=(300,-420,0)", "at=(300,-1420,0)");
    for clear in [
        &gone,
        &report_of(&moved),
        &report_of(&short),
        &report_of(&split),
    ] {
        let told = rows(&blocked, clear);
        assert_eq!(told.len(), 1, "{told:#?}");
        assert_eq!(told[0].0, ChangeKind::Removed, "{told:#?}");
        assert_eq!(told[0].1[1], None, "{told:#?}");
    }
    assert_eq!(rows(&gone, &blocked)[0].0, ChangeKind::Added);

    // 1.5 mm where 2 mm were asked for: asking for less moves nothing.
    let near = format!("{DOOR}{TWO_MM}").replace("\"gap\",2", "\"gap\",1.5");
    let near_report = report_of(&near);
    for less in ["clearance=1", "clearance=2,ignore=[side]"] {
        let source = near.replace("clearance=2,ignore=[hinge]", less);
        let source = source.replace("ignore=[side]", "ignore=[side,hinge]");
        let source = source.replace("clearance=1)", "clearance=1,ignore=[hinge])");
        let told = rows(&near_report, &report_of(&source));
        assert_eq!(told.len(), 1, "{less}: {told:#?}");
        assert_eq!(told[0].0, ChangeKind::NotComparable, "{less}: {told:#?}");
        assert!(
            text(&told[0].1[1]).contains("not 2 mm"),
            "{less}: {told:#?}"
        );
    }
}
