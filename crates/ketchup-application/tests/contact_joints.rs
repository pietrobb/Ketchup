use ketchup_application::validation::{
    assistant_validation_context, assistant_validation_context_with_worker_cancellation,
};
use ketchup_application::{
    AssistantValidationSelection, DocumentSession, SaveOptions, SessionSettings,
};
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, RuleProgramSource, Snapshot, Transform,
};
use ketchup_model::exact_product::ExactResultRegistry;
use ketchup_model::persistence::ContainerData;
use serde_json::Value;
use std::sync::{Arc, atomic::AtomicBool};
use std::time::Duration;

fn apply(session: &mut DocumentSession, source: &str) {
    session
        .apply_rule_program(
            RuleProgramSource {
                variants: Default::default(),
                file_name: "contact.star".into(),
                source: source.into(),
                overrides: Default::default(),
            },
            false,
        )
        .unwrap();
}
fn check(snapshot: &Snapshot, cancelled: bool) -> Value {
    assistant_validation_context_with_worker_cancellation(
        snapshot,
        &ExactResultRegistry::default(),
        &AssistantValidationSelection::only(&["group_connectivity"]),
        &ContainerData::default(),
        None,
        Duration::from_secs(60),
        Arc::new(AtomicBool::new(cancelled)),
    )
}
fn edit(session: &mut DocumentSession, command: CanonicalCommand) {
    let proposal = session
        .plan_commands(CommandBatch::new(vec![command]))
        .unwrap();
    session.apply_proposal(&proposal).unwrap();
}
fn gravity(snapshot: &Snapshot) -> Value {
    assistant_validation_context_with_worker_cancellation(
        snapshot,
        &ExactResultRegistry::default(),
        &AssistantValidationSelection::only(&["gravity_support"]),
        &ContainerData::default(),
        None,
        Duration::from_secs(60),
        Arc::new(AtomicBool::new(false)),
    )["gravity_support"]
        .clone()
}
fn unsupported(gravity: &Value) -> Vec<&str> {
    gravity["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|issue| issue["code"] == "gravity.unsupported")
        .map(|issue| issue["name"].as_str().unwrap())
        .collect()
}
/// Two sides stand on the floor; the shelf between them touches them only
/// from the side, so only a joint can carry it.
const SIDES: &str =
    "floor(0)\nl=board('left',(18,400,600))\nr=board('right',(18,400,600),at=(582,0,0))\n";
const SOURCE: &str = "a=box('a',(10,10,10))\nb=box('b',(10,10,10),at=(30,0,0))\njoint(a,b,kind='fixed',name='physical',max_gap=2)";

#[test]
fn a_dowelled_shelf_hangs_on_its_sides_and_side_contact_alone_carries_nothing() {
    let _turn = crate::integration_support::file_turn();
    let mut session = DocumentSession::default();
    let shelf = "s=board('shelf',(564,400,18),at=(18,0,300))\n";
    let dowels =
        "dowels(l,s,dowel='8x35',count=2,margin=50)\ndowels(r,s,dowel='8x35',count=2,margin=50)";
    apply(&mut session, &format!("{SIDES}{shelf}{dowels}"));
    assert_eq!(session.snapshot().contact_joints().len(), 2);
    let joined = gravity(&session.snapshot());
    assert_eq!(joined["state"], "passed", "{joined:#}");
    assert_eq!(joined["unsupported_count"], 0, "{joined:#}");
    assert_eq!(joined["checked_occurrence_count"], 3, "{joined:#}");
    // That the dowels fasten is kept in the file.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dowelled.ketchup");
    session
        .save(&path, SaveOptions { overwrite: false })
        .unwrap();
    let reopened = DocumentSession::open(&path, SessionSettings::default()).unwrap();
    assert_eq!(gravity(&reopened.snapshot())["state"], "passed");
    apply(&mut session, &format!("{SIDES}{shelf}"));
    assert!(session.snapshot().contact_joints().is_empty());
    let loose = gravity(&session.snapshot());
    assert_eq!(loose["state"], "failed", "{loose:#}");
    assert_eq!(unsupported(&loose), ["shelf"], "{loose:#}");
}

// Load path of the original desk, including the upper apron, not a bare pair of legs.
const PANEL_FRAME: &str = "floor(0)\n\
    t=board('top',(2200,970,29),at=(0,0,731))\n\
    l=board('left',(29,810,731),at=(61,80,0))\n\
    r=board('right',(29,810,731),at=(2110,80,0))\n\
    a=board('apron',(2020,29,170),at=(90,780,561))\n\
    joint(l,t,kind='dowel',name='lt')\njoint(r,t,kind='dowel',name='rt')\n\
    joint(l,a,kind='dowel',name='la')\njoint(r,a,kind='dowel',name='ra')\n\
    joint(t,a,kind='dowel',name='ta')\n";

#[test]
fn lateral_sway_under_reversed_edge_load_needs_a_connected_load_path() {
    let _turn = crate::integration_support::file_turn();
    let mut session = DocumentSession::default();
    let mut inspect = |extra: &str| {
        apply(&mut session, &format!("{PANEL_FRAME}{extra}"));
        let report = session.validators(&AssistantValidationSelection::only(&["lateral_sway"]));
        assert_eq!(report["lateral_sway"]["complete"], false, "{report}");
        report["lateral_sway"].clone()
    };
    let original = inspect("");
    assert_eq!(
        original["issues"][0]["code"], "physics.lateral_sway_exceeded",
        "{original}"
    );
    let lower = "b=board('rail',(2020,29,170),at=(90,780,100))\n";
    let left = format!("{lower}joint(l,b,kind='screw',name='lb')\n");
    let both = format!("{left}joint(r,b,kind='screw',name='rb')\n");
    for loose in [lower, &left] {
        assert_eq!(inspect(loose)["evaluations"], original["evaluations"]);
    }
    let braced = inspect(&both);
    assert_ne!(braced["state"], "passed");
    // Independent integration from the pin at the floor with zero end moment at the top.
    for (result, reference) in [(&original, 2.8244259871), (&braced, 1.4201673227)] {
        let d = result["evaluations"][1]["displacement_mm"]
            .as_f64()
            .unwrap();
        assert!((d - reference).abs() < 1e-8, "{result}");
    }
    for result in [&original, &braced] {
        let v = &result["evaluations"];
        assert_eq!(v[0]["force_n"], -30.0);
        assert_eq!(v[1]["force_n"], 30.0);
        let d = v[1]["displacement_mm"].as_f64().unwrap();
        assert!(d > 0.0 && (d + v[0]["displacement_mm"].as_f64().unwrap()).abs() < 1e-9);
        assert!((d * v[1]["stiffness_n_per_mm"].as_f64().unwrap() - 30.0).abs() < 1e-9);
    }
    assert!(
        braced["evaluations"][1]["displacement_mm"]
            .as_f64()
            .unwrap()
            < original["evaluations"][1]["displacement_mm"]
                .as_f64()
                .unwrap()
    );
}

#[test]
fn lateral_sway_never_infers_a_fastening_from_contact_or_an_absent_floor() {
    let _turn = crate::integration_support::file_turn();
    let mut session = DocumentSession::default();
    let selection = AssistantValidationSelection::only(&["lateral_sway"]);
    apply(
        &mut session,
        &PANEL_FRAME.replace("kind='dowel'", "kind='rests'"),
    );
    let report = session.validators(&selection);
    assert_eq!(
        report["issues"][0]["code"],
        "physics.lateral_sway_unverified"
    );
    assert_eq!(report["state"], "not_evaluated");
    apply(&mut session, &PANEL_FRAME.replace("floor(0)", "floor(-50)"));
    let report = session.validators(&selection);
    assert_eq!(report["lateral_sway"]["evaluations"], serde_json::json!([]));
    assert_eq!(report["state"], "not_evaluated");
}

/// GRAV-1: only a joint of a kind the catalogue knows to fasten carries a part;
/// a joint that rests, or of a kind it does not know, carries nothing, though
/// group connectivity still checks that its parts meet. R1202ac §4: a runner
/// carries its part only while it travels level; upright, or with no axis
/// declared, the drawer slides down.
#[test]
fn only_a_fastening_kind_or_a_level_runner_carries_a_part() {
    let _turn = crate::integration_support::file_turn();
    let mut session = DocumentSession::default();
    let source = |part: &str, joint: &str| {
        format!(
            "{SIDES}s=board('{part}',(564,400,18),at=(18,0,300))\n\
             joint(l,s,{joint},name='left')\n\
             joint(r,s,{joint},name='right')"
        )
    };
    for runner in [
        "kind='runner',axis=(0,1,0)",
        "kind='Auszug',axis=(0,-400,0.5)",
    ] {
        apply(&mut session, &source("drawer", runner));
        let carried = gravity(&session.snapshot());
        assert_eq!(carried["state"], "passed", "{runner}: {carried:#}");
        assert_eq!(carried["unsupported_count"], 0, "{runner}: {carried:#}");
    }
    for joint in [
        "kind='runner',axis=(0,0,1)",
        "kind='drawer slide',axis=(0,1,0.1)",
        "kind='výsuv'",
        "kind='rests'",
        "kind='spoj'",
    ] {
        apply(&mut session, &source("shelf", joint));
        assert_eq!(session.snapshot().contact_joints().len(), 2, "{joint}");
        let carried = gravity(&session.snapshot());
        assert_eq!(carried["state"], "failed", "{joint}: {carried:#}");
        assert_eq!(unsupported(&carried), ["shelf"], "{joint}: {carried:#}");
        let connectivity = check(&session.snapshot(), false);
        assert_eq!(connectivity["state"], "passed", "{joint}: {connectivity:#}");
        assert_eq!(
            connectivity["group_connectivity"]["checked_joint_count"], 2,
            "{joint}: {connectivity:#}"
        );
    }
}

/// R1202ac §4: a fastening joint's `max_gap` had no bound, so a document joint
/// widened to a metre held a shelf moved 100 mm out in front of its sides.
#[test]
fn a_fastening_joint_holds_no_part_beyond_the_widest_joint_gap() {
    let _turn = crate::integration_support::file_turn();
    let mut session = DocumentSession::default();
    apply(
        &mut session,
        &format!(
            "{SIDES}s=board('shelf',(564,400,18),at=(18,0,300))\n\
             joint(l,s,kind='screw',name='left')\njoint(r,s,kind='screw',name='right')"
        ),
    );
    assert_eq!(gravity(&session.snapshot())["state"], "passed");
    let mut joints = session.snapshot().contact_joints().to_vec();
    for joint in &mut joints {
        joint.max_gap_mm = 1000.0;
    }
    edit(&mut session, CanonicalCommand::SetContactJoints { joints });
    let snapshot = session.snapshot();
    let shelf = snapshot
        .occurrences()
        .find(|part| part.name() == "shelf")
        .unwrap()
        .id();
    edit(
        &mut session,
        CanonicalCommand::SetOccurrenceTransform {
            id: shelf,
            transform: Transform::from_translation(18., -500., 300.).unwrap(),
        },
    );
    let lifted = gravity(&session.snapshot());
    assert_eq!(lifted["state"], "failed", "{lifted:#}");
    assert_eq!(unsupported(&lifted), ["shelf"], "{lifted:#}");
}

/// GRAV-1: a file saved before a joint knew whether it fastens stored every joint
/// as one that does not. Applying its unchanged program again reads the joints
/// anew as one Undo step: dowel, hinge and runner fasten, rests and kontakt do not.
/// Applying it once more changes nothing: no Undo step, the same digest.
#[test]
fn the_unchanged_program_reads_the_joints_of_an_older_file_again_once() {
    use ketchup_model::persistence::{self, LoadOutcome};
    let _turn = crate::integration_support::file_turn();
    let source = format!(
        "{SIDES}s=board('shelf',(564,400,18),at=(18,0,300))\n\
         w=board('drawer',(564,400,18),at=(18,0,100))\n\
         t=board('top',(600,400,18),at=(0,0,600))\n\
         d=board('door',(600,18,600),at=(0,-18,0))\n\
         joint(l,s,kind='dowel',name='dowel')\n\
         joint(r,d,kind='hinge',name='hinge')\n\
         joint(l,w,kind='runner',name='runner',axis=(0,1,0))\n\
         joint(l,t,kind='rests',name='rests')\n\
         joint(r,t,kind='kontakt',name='kontakt')"
    );
    let fastening = |snapshot: &Snapshot| {
        snapshot
            .contact_joints()
            .iter()
            .map(|joint| (joint.name.clone(), joint.fastens))
            .collect::<Vec<_>>()
    };
    let expected = [
        ("dowel", true),
        ("hinge", true),
        ("runner", true),
        ("rests", false),
        ("kontakt", false),
    ]
    .map(|(name, fastens)| (name.to_owned(), fastens));
    let mut session = DocumentSession::default();
    apply(&mut session, &source);
    assert_eq!(fastening(&session.snapshot()), expected);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("older.ketchup");
    session
        .save(&path, SaveOptions { overwrite: false })
        .unwrap();
    let format = |snapshot: &Snapshot| {
        let bytes = persistence::save(snapshot);
        u16::from_le_bytes([bytes[10], bytes[11]])
    };
    assert_eq!(format(&session.snapshot()), 123);
    let saved = std::fs::read(&path).unwrap();
    // The same document as the older Kečup saved it: no joint fastens.
    let LoadOutcome::Editable {
        mut document,
        container_data,
        ..
    } = persistence::load(&saved).unwrap()
    else {
        panic!("the saved file is editable")
    };
    let program = document.current_rule_program().unwrap().clone();
    let mut joints = document.current().contact_joints().to_vec();
    for joint in &mut joints {
        joint.fastens = false;
    }
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetContactJoints { joints },
        ]))
        .unwrap();
    document.bind_rule_program(program).unwrap();
    assert!(format(&document.current()) < 123);
    let older =
        persistence::save_document_store_current_snapshot(&document, &container_data).unwrap();
    std::fs::write(&path, older).unwrap();
    drop(session);

    let mut session = DocumentSession::open(&path, SessionSettings::default()).unwrap();
    assert!(
        fastening(&session.snapshot())
            .iter()
            .all(|(_, fastens)| !fastens)
    );
    assert_eq!(gravity(&session.snapshot())["state"], "failed");
    let undo_steps = session.visible_undo_steps();
    assert!(!session.is_modified());
    apply(&mut session, &source);
    assert_eq!(fastening(&session.snapshot()), expected);
    assert_eq!(session.visible_undo_steps(), undo_steps + 1);
    assert!(session.is_modified());
    assert_eq!(session.rule_program().map(|p| &p.source), Some(&source));
    let refreshed = session.snapshot().canonical_digest();

    apply(&mut session, &source);
    assert_eq!(session.visible_undo_steps(), undo_steps + 1);
    assert_eq!(session.snapshot().canonical_digest(), refreshed);
    assert_eq!(fastening(&session.snapshot()), expected);
}

/// An unchanged program over joints that already match is no edit at all: the
/// file stays unmodified, with no Undo step and the same digest.
#[test]
fn the_unchanged_program_over_current_joints_is_no_edit() {
    let _turn = crate::integration_support::file_turn();
    let source = format!(
        "{SIDES}s=board('shelf',(564,400,18),at=(18,0,300))\n\
         joint(l,s,kind='dowel',name='left')\njoint(r,s,kind='rests',name='right')"
    );
    let mut session = DocumentSession::default();
    apply(&mut session, &source);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("current.ketchup");
    session
        .save(&path, SaveOptions { overwrite: false })
        .unwrap();
    drop(session);
    let mut session = DocumentSession::open(&path, SessionSettings::default()).unwrap();
    let digest = session.snapshot().canonical_digest();
    let undo_steps = session.visible_undo_steps();
    apply(&mut session, &source);
    assert_eq!(session.visible_undo_steps(), undo_steps);
    assert!(!session.is_modified());
    assert_eq!(session.snapshot().canonical_digest(), digest);
}

#[test]
fn a_joint_carries_only_parts_measured_within_its_gap() {
    let _turn = crate::integration_support::file_turn();
    let mut session = DocumentSession::default();
    // 3 mm from each side.
    let source = |gap: f64| {
        format!(
            "{SIDES}s=board('shelf',(558,400,18),at=(21,0,300))\n\
             joint(l,s,kind='fixed',name='left',max_gap={gap})\n\
             joint(r,s,kind='fixed',name='right',max_gap={gap})"
        )
    };
    apply(&mut session, &source(1.0));
    let apart = gravity(&session.snapshot());
    assert_eq!(apart["state"], "failed", "{apart:#}");
    assert_eq!(unsupported(&apart), ["shelf"], "{apart:#}");
    apply(&mut session, &source(4.0));
    let within = gravity(&session.snapshot());
    assert_eq!(within["state"], "passed", "{within:#}");
    assert_eq!(within["unsupported_count"], 0, "{within:#}");
}

#[test]
fn physical_joint_survives_detachment_repair_history_reopen_and_endpoint_deletion() {
    let _turn = crate::integration_support::file_turn();
    let mut session = DocumentSession::default();
    apply(&mut session, SOURCE);
    let bad = check(&session.snapshot(), false);
    assert_eq!(bad["complete"], true, "{bad:#}");
    assert_eq!(bad["issue_count"], 1, "{bad:#}");
    let issue = &bad["issues"][0];
    assert_eq!(issue["kind"], "joint_without_contact");
    assert_eq!(issue["names"], serde_json::json!(["a", "b"]));
    assert_eq!(issue["distance_mm"], 20.);
    assert_eq!(issue["max_gap_mm"], 2.);
    assert_eq!(
        issue["origin_mm"],
        serde_json::json!([[0., 0., 0.], [30., 0., 0.]])
    );
    let snapshot = session.snapshot();
    let b = snapshot
        .occurrences()
        .find(|part| part.name() == "b")
        .unwrap()
        .id();
    edit(
        &mut session,
        CanonicalCommand::SetOccurrenceTransform {
            id: b,
            transform: Transform::from_translation(12., 0., 0.).unwrap(),
        },
    );
    assert!(session.rule_program().is_none());
    let repaired = check(&session.snapshot(), false);
    assert_eq!(repaired["state"], "passed", "{repaired:#}");
    assert_eq!(repaired["group_connectivity"]["checked_joint_count"], 1);
    session.undo().unwrap();
    assert_eq!(check(&session.snapshot(), false)["issue_count"], 1);
    session.redo().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("physical.ketchup");
    session
        .save(&path, SaveOptions { overwrite: false })
        .unwrap();
    drop(session);
    let mut session = DocumentSession::open(&path, SessionSettings::default()).unwrap();
    assert!(session.rule_program().is_none());
    assert_eq!(session.snapshot().contact_joints().len(), 1);
    assert_eq!(check(&session.snapshot(), false)["state"], "passed");
    edit(
        &mut session,
        CanonicalCommand::SetOccurrenceTransform {
            id: b,
            transform: Transform::from_translation(30., 0., 0.).unwrap(),
        },
    );
    assert_eq!(
        check(&session.snapshot(), false)["issues"][0]["distance_mm"],
        20.
    );
    edit(&mut session, CanonicalCommand::DeleteOccurrence { id: b });
    assert!(session.snapshot().contact_joints().is_empty());
    assert_eq!(check(&session.snapshot(), false)["state"], "passed");
    session.undo().unwrap();
    assert_eq!(check(&session.snapshot(), false)["issue_count"], 1);
}

#[test]
fn nested_rotated_joints_use_exact_distance_and_program_removal_clears_declarations() {
    let _turn = crate::integration_support::file_turn();
    let mut session = DocumentSession::default();
    let source = "a=extrude('a',profile=[(0,0),(100,0),(0,100)],distance=20)\nb=box('b',(20,20,20),at=(70,70,0))\njoint(a,b,kind='fixed',name='physical')\nc=component('c',[a,b])\ninstance('copy',c,at=(300,0,0),x=(0,1,0))";
    apply(&mut session, source);
    assert_eq!(session.snapshot().contact_joints().len(), 2);
    let report = check(&session.snapshot(), false);
    assert_eq!(report["complete"], true, "{report:#}");
    let joints = report["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "joint_without_contact")
        .collect::<Vec<_>>();
    assert_eq!(joints.len(), 2, "{report:#}");
    for issue in &joints {
        assert!((issue["distance_mm"].as_f64().unwrap() - 40. / 2f64.sqrt()).abs() < 1e-6);
        assert_ne!(issue["instance_paths"][0], issue["instance_paths"][1]);
        assert_eq!(
            issue["instance_paths"][0]["root"],
            issue["instance_paths"][1]["root"]
        );
    }
    assert!(
        joints
            .iter()
            .any(|i| i["names"] == serde_json::json!(["copy/a", "copy/b"]))
    );
    apply(
        &mut session,
        &source.replace("joint(a,b,kind='fixed',name='physical')\n", ""),
    );
    assert!(session.snapshot().contact_joints().is_empty());
    assert!(
        check(&session.snapshot(), false)["issues"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["kind"] != "joint_without_contact")
    );
}

#[test]
fn kinematic_joints_do_not_require_contact_and_missing_measurement_is_not_passed() {
    let _turn = crate::integration_support::file_turn();
    let mut session = DocumentSession::default();
    apply(&mut session, SOURCE);
    let snapshot = session.snapshot();
    for report in [
        check(&snapshot, true),
        assistant_validation_context(
            &snapshot,
            &ExactResultRegistry::default(),
            &AssistantValidationSelection::only(&["group_connectivity"]),
        ),
    ] {
        assert_eq!(report["complete"], false, "{report:#}");
        assert_eq!(report["state"], "not_evaluated");
        assert_eq!(report["issue_count"], 0);
    }
    apply(
        &mut session,
        "a=box('a',(10,10,10))\nb=box('b',(10,10,10),at=(300,0,0))\njoint(a,b,kind='motion',motion=slide((1,0,0),0,100),position=20)",
    );
    assert!(session.snapshot().contact_joints().is_empty());
    let report = check(&session.snapshot(), false);
    assert_eq!(report["state"], "passed", "{report:#}");
    assert_eq!(report["group_connectivity"]["checked_joint_count"], 0);
}
