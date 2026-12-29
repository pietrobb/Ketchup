//! Clearance expectations use the machined solids, including separated pairs.
use ketchup_application::{
    DocumentSession, SessionSettings, verify_rule_program_all, verify_rule_program_exact,
};
use ketchup_model::document::{CanonicalCommand, CommandBatch, RuleProgramSource};
use ketchup_model::persistence::ContainerData;
use std::sync::{Arc, atomic::AtomicBool};
use std::time::Duration;

/// One deadline for the whole request, as in the app, but long enough that a
/// slow runner never stops the checks: these tests check what the checks find,
/// and a stopped check (`checks_unverified`) is tested in `program_isolation`.
fn checked(source: String) -> (ketchup_program::Report, serde_json::Value) {
    let (report, exact) = checked_by(source, false);
    (report, exact.expect("declared clearance must be measured"))
}

/// Checked as an edit is, or with `all` as an explicit validation.
fn checked_by(source: String, all: bool) -> (ketchup_program::Report, Option<serde_json::Value>) {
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
    let verify = if all {
        verify_rule_program_all
    } else {
        verify_rule_program_exact
    };
    let exact = verify(
        &applied.snapshot,
        &applied.model,
        &mut report,
        &ContainerData::default(),
        None,
        deadline,
        Arc::new(AtomicBool::new(false)),
    );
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

/// Capability review 1777: the joint of `hinge()` took whatever reveal it found.
#[test]
fn a_door_hinged_a_hair_from_its_side_is_named_on_the_exact_solids() {
    let _turn = crate::integration_support::file_turn();
    let (report, exact) = checked(
        "side=box('side',(18,450,600),grounded=True)\n\
         door=box('door',(560,18,560),at=(18.3,0,20))\nhinge(door,side)\n"
            .into(),
    );
    assert_eq!(exact["state"], "verified", "{exact}");
    let near: Vec<_> = (report.issues.iter())
        .filter(|issue| issue.kind.starts_with("near_gap"))
        .collect();
    assert_eq!(near.len(), 1, "{:?}", report.issues);
    assert_eq!(near[0].kind, "near_gap");
    assert_eq!(near[0].parts, ["side", "door"]);
    assert!(near[0].message.contains("0.3 mm apart"), "{near:?}");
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

/// Review run 1820: the hollow of a part whose solid is not followed counted as
/// material, so what stood in it near one wall passed for a fit.
#[test]
fn a_slip_inside_a_hollow_part_is_named_whichever_operation_hollowed_it() {
    let _turn = crate::integration_support::file_turn();
    let tray = "tray=box('tray',(200,200,100),grounded=True)\n";
    let block = "block=box('block',(50,50,50),at=(5.3,75,20),grounded=True)\n";
    let shelled = format!("{tray}shell(tray,thickness=5,open=['z+'])\n{block}");
    let pocketed = format!("{tray}pocket(tray,'z+',rect=(5,5,195,195),depth=95)\n{block}");
    let half = "tray=revolve('tray',profile=[(100,0),(105,0),(105,100),(100,100)],axis=[(0,0),(0,1)],angle=180,grounded=True)\n";
    let turned = format!("{half}block=box('block',(20,40,20),at=(79.197,30,-10),grounded=True)\n");
    // Right through the hollow, out at both ends (review run 1822): the ends of
    // the box of a solid that is not followed are no walls to a bar in them.
    let through =
        format!("{half}block=box('block',(20,120,20),at=(79.197,-10,-10),grounded=True)\n");
    let through_whole = through.replace("angle=180", "angle=360");
    let channel = "channel=sweep('channel',profile=[(0,0),(50,0),(50,40),(45,40),(45,5),(5,5),(5,40),(0,40)],path=[(0,0,0),(0,0,200)],grounded=True)\n\
                   rail=box('rail',(20,20,220),at=(-25.3,10,-10),grounded=True)\n"
        .to_owned();
    // Fits: a lid's lip between the walls of the hollow, and a peg in a slot
    // through a wall, also of a solid that is not followed.
    let lip = format!(
        "{tray}shell(tray,thickness=5,open=['z+'])\n\
         lip=box('lip',(189.4,189.4,10),at=(5.3,5.3,88),grounded=True)\n"
    );
    let peg = format!(
        "{tray}shell(tray,thickness=5,open=['z+'])\n\
         slot=box('slot',(10,10,10),at=(-2,95,45),tool=True)\nsubtract(tray,slot)\n\
         peg=box('peg',(30,9.4,9.4),at=(-10,95.3,45.3),grounded=True)\n"
    );
    let turned_peg = format!(
        "{half}slot=box('slot',(20,10,60),at=(95,45,-30),tool=True)\nsubtract(tray,slot)\n\
         peg=box('peg',(30,9.4,9.4),at=(90,45.3,-4.7),grounded=True)\n"
    );
    let swept = "board=box('board',(100,100,18),grounded=True)\n\
                 pocket(board,'z+',rect=(45,45,55,55),depth=18)\n\
                 bar=sweep('bar',profile=[(-4.7,-4.7),(4.7,-4.7),(4.7,4.7),(-4.7,4.7)],path=[(50,50,-20),(50,50,60)],grounded=True)\n"
        .to_owned();
    for (source, named) in [
        (&pocketed, true),
        (&shelled, true),
        (&turned, true),
        (&through_whole, true),
        (&through, true),
        (&channel, true),
        (&lip, false),
        (&peg, false),
        (&turned_peg, false),
        (&swept, false),
    ] {
        let (report, exact) = checked(source.clone());
        let near: Vec<_> = (report.issues.iter())
            .filter(|issue| issue.kind.starts_with("near_gap"))
            .collect();
        assert_eq!(exact["state"], "verified", "{source}: {exact}");
        // The fits are as near: silent because they are fits.
        let gap = report.relations.iter().find_map(|r| r.gap_mm);
        assert!(
            gap.is_some_and(|mm| (mm - 0.3).abs() < 0.001),
            "{source}: {gap:?}"
        );
        assert_eq!(near.len(), usize::from(named), "{source}: {near:?}");
        assert!(
            near.iter()
                .all(|issue| issue.kind == "near_gap" && issue.message.contains("0.3 mm apart")),
            "{near:?}"
        );
    }
}

/// Review run 1751: with a layer hidden, a measured collision of shaped parts
/// on it became `collision_unverified`, a stated gap stayed unmeasured, and the
/// advice to validate again could not help.
#[test]
fn hiding_a_layer_changes_neither_the_collisions_nor_the_measured_gaps() {
    let _turn = crate::integration_support::file_turn();
    // Triangles whose slanted faces overlap by a sliver, or stay 0.5 mm apart,
    // while their boxes meet: only the exact solids tell the two cases.
    let apart = std::f64::consts::FRAC_1_SQRT_2;
    let mut source = String::new();
    for (index, (name, corner)) in [("hit", -2.0), ("stated", apart), ("near", apart)]
        .into_iter()
        .enumerate()
    {
        let x = index * 1000;
        source += &format!(
            "{name}=extrude('{name}',profile=[(0,0),(100,0),(0,100)],distance=50,at=({x},0,0),grounded=True)\n\
             {name}_site=extrude('{name} site',profile=[(100,100),({corner},100),(100,{corner})],distance=50,at=({x},0,0),grounded=True,tags=['site'])\n"
        );
    }
    source += "expect_gap(stated,stated_site,0.5)\n";
    let deadline =
        ketchup_application::program_isolation::CheckDeadline::after(Duration::from_secs(600));
    let mut session = DocumentSession::new(SessionSettings::default());
    let applied = session
        .apply_rule_program_by(
            RuleProgramSource {
                variants: Default::default(),
                file_name: "hidden.star".into(),
                source,
                overrides: Default::default(),
            },
            false,
            deadline,
        )
        .unwrap();
    let site = (applied.snapshot.tags())
        .find(|tag| tag.name() == "site")
        .unwrap()
        .id();
    let mut shown = None;
    for visible in [true, false, false, true] {
        let batch = CommandBatch::new(vec![CanonicalCommand::SetTagVisibility {
            id: site,
            visible,
        }]);
        let proposal = session.plan_commands(batch).unwrap();
        session.apply_proposal(&proposal).unwrap();
        for verify in [verify_rule_program_exact, verify_rule_program_all] {
            let mut report = applied.report.clone();
            let exact = verify(
                &session.snapshot(),
                &applied.model,
                &mut report,
                &ContainerData::default(),
                None,
                deadline,
                Arc::new(AtomicBool::new(false)),
            )
            .unwrap();
            let at = format!("site shown {visible}: {:?} {exact}", report.issues);
            let found: Vec<_> = (report.issues.iter())
                .map(|issue| (issue.kind, issue.parts.join("+")))
                .collect();
            assert_eq!(
                found,
                [
                    ("collision", "hit site+hit".to_owned()),
                    ("near_gap", "near+near site".to_owned())
                ],
                "{at}"
            );
            assert!(report.issues[0].message.contains("mm\u{b3}"), "{at}");
            assert_eq!(exact["state"], "verified", "{at}");
            assert_eq!(exact["not_evaluated"], serde_json::json!([]), "{at}");
            let gap = exact["measurements"][0]["distance_mm"].as_f64();
            assert!(gap.is_some_and(|gap| (gap - 0.5).abs() < 0.001), "{at}");
            // What is hidden counts, and the answer says which parts are.
            let hidden: &[&str] = if visible {
                &[]
            } else {
                &["hit site", "near site", "stated site"]
            };
            assert_eq!(exact["hidden_parts"], serde_json::json!(hidden), "{at}");
            assert_eq!(exact["hidden_parts_total"], hidden.len(), "{at}");
            let answer = serde_json::to_value((&report.issues, &report.relations)).unwrap();
            assert_eq!(shown.get_or_insert_with(|| answer.clone()), &answer, "{at}");
        }
    }
}

/// Review run 1756: a joint without `max_gap` says how far apart the solids are,
/// and so does the relation of its parts, also when the bounds of the solids
/// alone prove that they do not touch: an `intersect()`, a gap within the fit.
#[test]
fn a_joint_that_does_not_touch_says_by_how_much() {
    let _turn = crate::integration_support::file_turn();
    let wedge = "a = extrude('a', profile = [(0, 0), (100, 0), (0, 100)], distance = 50, grounded = True)\n";
    let disc = "a = extrude('a', profile = [['front', (150, 0), (-150, 0), {'center': (0, 0)}], ['back', (-150, 0), (150, 0), {'center': (0, 0)}]], distance = 50, grounded = True)\n";
    let trimmed = "a = box('a', (60, 60, 800), grounded = True)\ntrim(a, (0, 0, 700), (0, 0, 1))\n";
    let common = "a = box('a', (60, 60, 800), grounded = True)\nintersect(a, box('t', (60, 60, 700), tool = True))\n";
    let pocketed = "a = box('a', (60, 60, 800), grounded = True)\npocket(a, 'z+', rect = (0, 0, 60, 60), depth = 100)\n";
    let turned = "a = revolve('a', profile = [(0, 0), (30, 0), (30, 800), (0, 800)], axis = [(0, 0), (0, 1)], grounded = True)\nplace(a, origin = (0, 0, 0), z = (0, -1, 0), x = (1, 0, 0))\ntrim(a, (0, 0, 700), (0, 0, 1))\n";
    for (a, at, gap) in [
        (wedge, "(90, 90, 0)", 80.0 / 2.0_f64.sqrt()),
        (wedge, "(90, 90, 50)", 80.0 / 2.0_f64.sqrt()),
        (disc, "(120, 120, 0)", 120.0 * 2.0_f64.sqrt() - 150.0),
        (trimmed, "(0, 0, 800)", 100.0),
        (trimmed, "(0, 0, 800.009)", 100.009),
        (common, "(0, 0, 800)", 100.0),
        (pocketed, "(0, 0, 800)", 100.0),
        (turned, "(-25, -25, 800)", 100.0),
    ] {
        for all in [false, true] {
            let (report, exact) = checked_by(
                format!(
                    "{a}b = box('b', (50, 50, 50), at = {at}, grounded = True)\njoint(a, b, kind = 'glue')\n"
                ),
                all,
            );
            let at = format!("{a}{at} all {all}: {:?} {exact:?}", report.issues);
            assert_eq!(exact.unwrap()["state"], "verified", "{at}");
            let joint: Vec<_> = (report.issues.iter())
                .filter(|issue| issue.kind.starts_with("joint_"))
                .collect();
            assert_eq!(joint.len(), 1, "{at}");
            assert_eq!(joint[0].kind, "joint_without_contact", "{at}");
            let said = format!("{} mm apart", (gap * 1000.0).round() / 1000.0);
            assert!(joint[0].message.contains(&said), "{at}");
            let related = (report.relations.iter()).find_map(|relation| relation.gap_mm);
            assert!(related.is_some_and(|mm| (mm - gap).abs() < 0.06), "{at}");
        }
    }
}

/// Review run 1752: a check stopped by its time limit gave the overlap of the
/// boxes as the measured distance of solids 0.5 mm apart.
#[test]
fn a_check_out_of_time_leaves_a_stated_gap_unverified_not_failed() {
    let _turn = crate::integration_support::file_turn();
    let corner = std::f64::consts::FRAC_1_SQRT_2;
    let long =
        ketchup_application::program_isolation::CheckDeadline::after(Duration::from_secs(600));
    let mut session = DocumentSession::new(SessionSettings::default());
    let applied = session
        .apply_rule_program_by(
            RuleProgramSource {
                variants: Default::default(),
                file_name: "late.star".into(),
                source: format!(
                    "a=extrude('a',profile=[(0,0),(100,0),(0,100)],distance=50,grounded=True)\n\
                     b=extrude('b',profile=[(100,100),({corner},100),(100,{corner})],distance=50,grounded=True)\n\
                     expect_gap(a,b,0.5)\n"
                ),
                overrides: Default::default(),
            },
            false,
            long,
        )
        .unwrap();
    let check = |deadline| {
        let mut report = applied.report.clone();
        let exact = verify_rule_program_exact(
            &applied.snapshot,
            &applied.model,
            &mut report,
            &ContainerData::default(),
            None,
            deadline,
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        let stated: Vec<_> = (report.issues.into_iter())
            .filter(|issue| issue.kind.starts_with("expectation"))
            .map(|issue| (issue.kind, issue.message, issue.hint))
            .collect();
        (stated, exact)
    };
    let none = ketchup_application::program_isolation::CheckDeadline::after(Duration::ZERO);
    let (stated, exact) = check(none);
    assert_eq!(exact["not_evaluated"][0]["reason"], "time_limit", "{exact}");
    assert_eq!(
        exact["measurements"][0]["state"], "not_evaluated",
        "{exact}"
    );
    assert_eq!(stated.len(), 1, "{stated:?}");
    assert_eq!(stated[0].0, "expectation_unverified", "{stated:?}");
    assert!(stated[0].2.contains("time_limit"), "{stated:?}");
    let (stated, exact) = check(long);
    assert_eq!(exact["state"], "verified", "{exact}");
    assert_eq!(stated, [], "{exact}");
}

/// Review run 1753: what a reach condition takes for the end of a cut part is
/// where the built solid ends, read off its measured distance to a lid above.
#[test]
fn a_reach_condition_ends_a_cut_part_where_its_solid_ends() {
    let _turn = crate::integration_support::file_turn();
    let post = "p{i} = box('p{i}', (60, 60, 800), at = ({x}, 0, 0), grounded = True)\n";
    let turned = "p{i} = revolve('p{i}', profile = [(0, 0), (30, 0), (20, 800), (0, 800)], axis = [(0, 0), (0, 1)], grounded = True)\n\
         place(p{i}, origin = ({x}, 0, 0), z = (0, -1, 0), x = (1, 0, 0))\n";
    let round = "p{i} = extrude('p{i}', profile = [['side', (30, 0), (-30, 0), {'center': (0, 0)}], ['back', (-30, 0), (30, 0), {'center': (0, 0)}]], distance = 800, at = ({x}, 0, 0), grounded = True)\n";
    let cases = [
        (post, "trim(p{i}, (0, 0, 700), (0, 0, 1))", 700.0),
        (post, "trim(p{i}, ({x}, 0, 750), (1, 0, 1))", 750.0),
        (
            post,
            "trim(p{i}, ({x}, 0, 750), (1, 0, 1))\ntrim(p{i}, ({x} + 20, 0, 0), (-1, 0, 0))",
            730.0,
        ),
        (
            post,
            "pocket(p{i}, 'z+', rect = (0, 0, 60, 60), depth = 25)",
            775.0,
        ),
        (
            post,
            "pocket(p{i}, 'z+', rect = (0, 0, 30, 60), depth = 25)",
            800.0,
        ),
        (
            post,
            "hole(p{i}, 'z+', at = (30, 30), diameter = 40, depth = 50)",
            800.0,
        ),
        (
            post,
            "fillet(p{i}, edges = [('x+', 'z+'), ('x-', 'z+')], radius = 20)",
            800.0,
        ),
        (
            post,
            "union(p{i}, box('t{i}', (20, 20, 90), at = ({x} + 20, 20, 790), tool = True))\n\
             trim(p{i}, (0, 0, 850), (0, 0, 1))",
            850.0,
        ),
        (round, "trim(p{i}, (0, 0, 640), (0, 0, 1))", 640.0),
        (turned, "trim(p{i}, (0, 0, 640), (0, 0, 1))", 640.0),
    ];
    let mut source = String::new();
    for (index, (body, cut, top)) in cases.iter().enumerate() {
        let gap = 1000.0 - top;
        source += &format!(
            "{body}{cut}\n\
             lid{{i}} = box('lid{{i}}', (200, 200, 20), at = ({{x}} - 70, -70, 1000), grounded = True)\n\
             expect_gap(p{{i}}, lid{{i}}, {gap}, name = 'solid {{i}}')\n\
             expect('reach {{i}}', terms = [(1, ('reach', p{{i}}, (0, 0, 1)))], value = {top})\n"
        )
        .replace("{i}", &index.to_string())
        .replace("{x}", &(index * 1000).to_string());
    }
    let deadline =
        ketchup_application::program_isolation::CheckDeadline::after(Duration::from_secs(600));
    let mut session = DocumentSession::new(SessionSettings::default());
    let applied = session
        .apply_rule_program_by(
            RuleProgramSource {
                variants: Default::default(),
                file_name: "ends.star".into(),
                source,
                overrides: Default::default(),
            },
            false,
            deadline,
        )
        .unwrap();
    let mut report = applied.report.clone();
    let exact = verify_rule_program_all(
        &applied.snapshot,
        &applied.model,
        &mut report,
        &ContainerData::default(),
        None,
        deadline,
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    assert_eq!(exact["measurements_total"], cases.len(), "{exact}");
    assert_eq!(exact["distance_measurements_state"], "verified", "{exact}");
    let stated: Vec<_> = (report.issues.iter())
        .filter(|issue| issue.kind.starts_with("expectation"))
        .map(|issue| &issue.message)
        .collect();
    assert_eq!(stated, Vec::<&String>::new());
}

/// Review run 1755: a joint with `max_gap` between shaped parts passed when the
/// exact check proved the solids apart without measuring how far; without
/// `max_gap` it failed, but did not say by how much (run 1756). Where the boxes
/// alone were too far apart, their gap was given as that of the solids (1757).
#[test]
fn a_joint_across_a_gap_is_judged_on_the_finished_solids() {
    let _turn = crate::integration_support::file_turn();
    let post = |height: f64| format!("post = box('post', (60, 60, {height}), grounded = True)\n");
    let trimmed = post(800.0) + "trim(post, (0, 0, 700), (0, 0, 1))\n";
    let slanted = post(800.0) + "trim(post, (0, 0, 800), (1, 0, 1))\n";
    let drilled = post(800.0) + "hole(post, 'z+', at = (30, 30), diameter = 8, depth = 20)\n";
    // The beam above the post, and what the joint has to say: `None` when it
    // holds the parts together.
    for (name, post, z, max_gap, apart) in [
        ("touching boxes", &trimmed, 800.0, 0, Some("100 mm apart")),
        ("touching", &trimmed, 700.0, 0, None),
        ("drilled in fit", &drilled, 800.009, 0, None),
        ("trimmed", &trimmed, 802.0, 3, Some("102 mm apart")),
        ("boxes overlap", &trimmed, 790.0, 3, Some("90 mm apart")),
        ("boxes beyond", &trimmed, 804.0, 3, Some("are 104 mm apart")),
        (
            "beyond, no gap",
            &trimmed,
            805.0,
            0,
            Some("are 105 mm apart"),
        ),
        ("whole", &post(800.0), 802.0, 3, None),
        ("short", &post(700.0), 802.0, 3, Some("102 mm apart")),
        ("within", &trimmed, 702.0, 3, None),
        ("slanted within", &slanted, 802.0, 3, None),
        ("drilled within", &drilled, 802.0, 3, None),
        ("drilled", &drilled, 804.0, 3, Some("4 mm apart")),
    ] {
        let source = format!(
            "{post}beam = box('beam', (60, 60, 60), at = (0, 0, {z}))\n\
             joint(post, beam, kind = 'fixed', max_gap = {max_gap})\n"
        );
        for all in [false, true] {
            let (report, exact) = checked_by(source.clone(), all);
            let at = format!("{name}, all {all}: {:?} {exact:?}", report.issues);
            if let Some(exact) = &exact {
                assert_eq!(exact["state"], "verified", "{at}");
            }
            let joint: Vec<_> = (report.issues.iter())
                .filter(|issue| issue.kind.starts_with("joint_"))
                .collect();
            assert_eq!(joint.len(), usize::from(apart.is_some()), "{at}");
            if let Some(apart) = apart {
                assert_eq!(joint[0].kind, "joint_without_contact", "{at}");
                assert!(joint[0].message.contains(apart), "{at}");
                let allowed = format!("allowed gap {max_gap} mm");
                assert!(joint[0].message.contains(&allowed), "{at}");
                let relation = (report.relations.iter())
                    .find(|relation| !relation.joints.is_empty())
                    .unwrap_or_else(|| panic!("{at}"));
                assert!(!relation.approx, "{at}");
                let gap = relation.gap_mm.unwrap_or_else(|| panic!("{at}"));
                assert!(apart.ends_with(&format!("{gap} mm apart")), "{gap} {at}");
            }
            // A beam the joint does not reach is not held up by it either.
            let floats = (report.issues.iter()).any(|issue| issue.kind == "floating_part");
            assert_eq!(floats, apart.is_some(), "{at}");
        }
    }
}
