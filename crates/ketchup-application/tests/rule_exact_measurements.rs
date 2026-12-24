//! Clearance expectations use the machined solids, including separated pairs.
use ketchup_application::{DocumentSession, SessionSettings, verify_rule_program_exact};
use ketchup_model::document::RuleProgramSource;
use ketchup_model::persistence::ContainerData;
use std::sync::{Arc, atomic::AtomicBool};
use std::time::Duration;

/// One deadline for the whole request, as in the app, but long enough that a
/// slow runner never stops the checks: these tests check what the checks find,
/// and a stopped check (`checks_unverified`) is tested in `program_isolation`.
fn checked(source: String) -> (ketchup_program::Report, serde_json::Value) {
    let deadline =
        ketchup_application::program_isolation::CheckDeadline::after(Duration::from_secs(600));
    let mut session = DocumentSession::new(SessionSettings::default());
    let applied = session
        .apply_rule_program_by(
            RuleProgramSource {
                variants: Default::default(),
                file_name: "clearance.star".into(),
                source,
                overrides: Default::default(),
            },
            false,
            deadline,
        )
        .unwrap();
    let mut report = applied.report;
    let exact = verify_rule_program_exact(
        &applied.snapshot,
        &applied.model,
        &mut report,
        &ContainerData::default(),
        None,
        deadline,
        Arc::new(AtomicBool::new(false)),
    )
    .expect("declared clearance must be measured");
    (report, exact)
}

#[test]
fn modular_cabinet_exact_check_measures_all_eight_openings() {
    let _turn = crate::integration_support::file_turn();
    let started = std::time::Instant::now();
    let (report, exact) =
        checked(include_str!("../../../examples/programs/modular-doweled-cabinet.star").into());
    eprintln!("88-part native check {:?}: {exact}", started.elapsed());
    assert_eq!(report.bom.total_parts, 88);
    assert_eq!(exact["state"], "verified", "{exact}");
    assert_eq!(exact["collisions"], 0, "{exact}");
    assert_eq!(exact["measurements_total"], 8, "{exact}");
    for measurement in exact["measurements"].as_array().unwrap() {
        assert_eq!(measurement["state"], "verified", "{measurement}");
        let right_lower = measurement["parts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|part| part == "lower 3 bottom");
        assert_eq!(
            measurement["distance_mm"],
            if right_lower { 650.0 } else { 400.0 },
            "{measurement}"
        );
    }
    assert!(report.issues.is_empty(), "{:?}", report.issues);
}

#[test]
fn parallel_graph_ranges_keep_collisions_and_distance_failures_in_the_second_range() {
    let _turn = crate::integration_support::file_turn();
    let (report, exact) = checked("for i in range(20):\n    p=box('outer '+str(i),(100,100,18),at=(i*200,0,0))\n    hole(p,'z+',at=(50,50),diameter=20,depth=6 if i==15 else 12)\n    q=box('inner '+str(i),(4,4,4),at=(i*200+48,48,10))\n    expect_gap(p,q,4)\n".into());
    assert_eq!(exact["state"], "verified", "{exact}");
    assert_eq!(exact["collisions"], 1, "{exact}");
    assert_eq!(exact["measurements_total"], 20, "{exact}");
    for measurement in exact["measurements"].as_array().unwrap() {
        let shallow = measurement["parts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|name| name == "outer 15");
        assert_eq!(
            measurement["distance_mm"],
            if shallow { 0.0 } else { 4.0 },
            "{measurement}"
        );
    }
    let failed: Vec<_> = report
        .issues
        .iter()
        .filter(|issue| issue.kind == "expectation_failed")
        .collect();
    assert_eq!(failed.len(), 1, "{:?}", report.issues);
    assert!(failed[0].parts.iter().any(|name| name == "outer 15"));
}

#[test]
fn a_body_inside_a_hole_or_pocket_has_four_mm_clearance() {
    let _turn = crate::integration_support::file_turn();
    for machining in [
        "hole(p, 'z+', at=(50,50), diameter=20, depth=12)",
        "pocket(p, 'z+', rect=(40,40,60,60), depth=12)",
        "tool=box('tool',(20,20,12),at=(40,40,6),tool=True)\nsubtract(p,tool)",
    ] {
        let (report, exact) = checked(format!(
            "p=box('p',(100,100,18))\n{machining}\n\
             q=box('q',(4,4,4),at=(48,48,10))\nexpect_gap(p,q,4)\n"
        ));
        assert_eq!(exact["state"], "verified", "{exact}");
        assert!(
            !report.issues.iter().any(|issue| matches!(
                issue.kind,
                "expectation_failed"
                    | "expectation_unverified"
                    | "collision"
                    | "collision_unverified"
            )),
            "{machining}: {report:?}"
        );
        let relation = report.relations.iter().find(|r| r.gap_mm == Some(4.0));
        assert!(relation.is_some(), "{report:?}");
    }
}

#[test]
fn separated_parts_keep_the_650_mm_measurement_after_unrelated_drilling_is_removed() {
    let _turn = crate::integration_support::file_turn();
    for machining in ["hole(p,'z-',at=(50,50),diameter=8,depth=12)", ""] {
        for required in [650, 649] {
            let (report, exact) = checked(format!(
                "p=box('bottom',(100,100,18))\n{machining}\n\
                 q=box('shelf',(100,100,18),at=(0,0,668))\n\
                 expect_gap(p,q,{required})\n"
            ));
            assert_eq!(exact["state"], "verified", "{exact}");
            assert_eq!(exact["distance_measurements_state"], "verified", "{exact}");
            assert_eq!(exact["measurements"][0]["distance_mm"], 650.0, "{exact}");
            assert!(
                !report
                    .issues
                    .iter()
                    .any(|i| i.kind == "expectation_unverified"),
                "{report:?}"
            );
            let failed = report
                .issues
                .iter()
                .find(|i| i.kind == "expectation_failed");
            assert_eq!(failed.is_some(), required != 650, "{report:?}");
            if let Some(failed) = failed {
                assert!(failed.message.contains("measured 650"), "{failed:?}");
            }
        }
    }
}

#[test]
fn a_shallow_groove_reports_collision_instead_of_inheriting_the_deep_groove_clearance() {
    let _turn = crate::integration_support::file_turn();
    for depth in [12, 6] {
        let (report, exact) = checked(format!(
            "p=box('p',(100,100,18))\n\
             pocket(p,'z+',rect=(40,-1,60,101),depth={depth})\n\
             q=box('q',(4,4,4),at=(48,48,10))\nexpect_gap(p,q,4)\n"
        ));
        assert_eq!(exact["state"], "verified", "{exact}");
        assert_eq!(
            exact["measurements"][0]["distance_mm"],
            if depth == 12 { 4.0 } else { 0.0 },
            "{exact}"
        );
        assert_eq!(
            exact["collisions"],
            if depth == 12 { 0 } else { 1 },
            "{exact}"
        );
        assert_eq!(
            report
                .issues
                .iter()
                .any(|issue| issue.kind == "expectation_failed"),
            depth == 6,
            "{report:?}"
        );
        assert!(
            !report
                .issues
                .iter()
                .any(|issue| issue.kind.ends_with("_unverified")),
            "{report:?}"
        );
    }
}

#[test]
fn almost_touching_solids_are_measured_without_being_asked_and_only_the_near_ones_named() {
    let _turn = crate::integration_support::file_turn();
    // The drilled board keeps its face 0.4 mm from the post; only the box of the
    // slanted one comes that near.
    let (report, exact) = checked(
        "post=box('post',(50,50,500),grounded=True)\n\
         near=box('near',(100,50,20),at=(50.4,0,100))\nhole(near,'z+',at=(50,25),diameter=8,depth=10)\n\
         far=extrude('far',profile=[(150,0),(150,100),(50.4,100)],distance=20,at=(0,0,300))\n"
            .into(),
    );
    assert_eq!(exact["state"], "verified", "{exact}");
    let named: Vec<_> = report
        .issues
        .iter()
        .filter(|issue| issue.kind.starts_with("near_gap"))
        .map(|issue| (issue.kind, issue.parts.clone()))
        .collect();
    assert_eq!(
        named,
        [("near_gap", vec!["post".to_owned(), "near".to_owned()])],
        "{:?}",
        report.issues
    );
    assert_eq!(exact["measurements_total"], 0, "{exact}");
}

#[test]
fn a_gap_at_the_edge_of_the_contact_fit_is_measured_too() {
    let _turn = crate::integration_support::file_turn();
    // Neither the search for collisions nor the one for near gaps asked for it.
    let (report, exact) = checked(
        "post=box('post',(100,100,1000),grounded=True)\n\
         saw=box('saw',(50,120,50),at=(-10,-10,900),tool=True)\nsubtract(post,saw)\n\
         beam=box('beam',(100,100,100),at=(100.01,0,0),grounded=True)\n"
            .into(),
    );
    assert_eq!(exact["state"], "verified", "{exact}");
    assert!(
        (report.issues.iter()).all(|issue| issue.kind != "near_gap_unverified"),
        "{:?}",
        report.issues
    );
}

#[test]
fn a_slip_inside_the_box_of_an_angle_is_named_and_the_clearance_of_a_fit_is_not() {
    let _turn = crate::integration_support::file_turn();
    let angle = "bracket=extrude('bracket',profile=[(0,0),(200,0),(200,18),(18,18),(18,200),(0,200)],distance=100,grounded=True)\n\
                 shelf=box('shelf',(100,100,100),at=(18.3,18.3,0),grounded=True)\n";
    let groove = "side=box('side',(18,300,700),grounded=True)\n\
                  pocket(side,'x+',rect=(100,-1,104,701),depth=8)\n\
                  back=box('back',(300,3.6,700),at=(10.2,100.2,0),grounded=True)\n";
    let bore = "board=box('board',(100,100,18),grounded=True)\n\
                hole(board,'z+',at=(50,50),diameter=8,depth=12)\n\
                pin=extrude('pin',profile=[['a',[53.8,50],[46.2,50],{'through':(50,53.8)}],['b',[46.2,50],[53.8,50],{'through':(50,46.2)}]],distance=30,at=(0,0,6.3),grounded=True)\n";
    let stated = format!("{angle}expect_gap(bracket,shelf,0.3)\n");
    // The same solids by other operations: the answer is theirs, not the operation's.
    let shelf = angle.split_once('\n').unwrap().1;
    let block = "bracket=box('bracket',(200,200,100),grounded=True)\n";
    let subtracted = format!(
        "{block}tool=box('tool',(200,200,102),at=(18,18,-1),tool=True)\nsubtract(bracket,tool)\n{shelf}"
    );
    let cut = format!(
        "{block}cut(bracket,profile=[(18,18),(201,18),(201,201),(18,201)],through=True,name='corner')\n{shelf}"
    );
    let drawn_groove = format!(
        "side=extrude('side',profile=[(0,0),(18,0),(18,100),(10,100),(10,104),(18,104),(18,300),(0,300)],distance=700,grounded=True)\n{}",
        groove.split_once("depth=8)\n").unwrap().1
    );
    // A pin near one side of an opening much larger than it, and an anchor
    // with 1 mm around it.
    let opening = "board=box('board',(100,100,18),grounded=True)\n\
                   hole(board,'z+',at=(50,50),diameter=80,depth=18,through=True)\n\
                   pin=extrude('pin',profile=[['a',[25,0],[-25,0],{'through':(0,25)}],['b',[-25,0],[25,0],{'through':(0,-25)}]],distance=30,at=(64.7,50,-5),grounded=True)\n";
    let anchor = "board=box('board',(100,100,18),grounded=True)\n\
                  hole(board,'z+',at=(50,50),diameter=14,depth=18,through=True)\n\
                  pin=extrude('pin',profile=[['a',[6,0],[-6,0],{'through':(0,6)}],['b',[-6,0],[6,0],{'through':(0,-6)}]],distance=30,at=(50,50,-5),grounded=True)\n";
    for (source, named) in [
        (angle, true),
        (&subtracted, true),
        (&cut, true),
        (opening, true),
        (&stated, false),
        (groove, false),
        (&drawn_groove, false),
        (bore, false),
        (anchor, false),
    ] {
        let (report, exact) = checked(source.to_owned());
        assert_eq!(exact["state"], "verified", "{source}: {exact}");
        let near: Vec<_> = (report.issues.iter())
            .filter(|issue| issue.kind.starts_with("near_gap"))
            .collect();
        assert_eq!(near.len(), usize::from(named), "{source}: {near:?}");
        assert!(
            near.iter()
                .all(|issue| issue.kind == "near_gap" && issue.message.contains("0.3 mm apart")),
            "{near:?}"
        );
    }
}
