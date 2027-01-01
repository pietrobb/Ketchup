use super::super::measurement::tests::integration_support;
use super::super::tests::setup;
use super::*;

#[test]
fn validator_catalog_uses_existing_document_checks_without_running_or_editing() {
    let (mut app, mut bridge) = setup();
    app.new_document();
    for has_program in [false, true] {
        if has_program {
            app.apply_program_source(source(false), false).unwrap();
        }
        let before = app.document.current().scene_query();
        let history = (app.undo_step_count(), app.redo_step_count());
        let selection = LiveBridge::selection(&app);
        let owner = app.document.current_rule_program().cloned();
        let request = serde_json::from_value(json!({"method":"list_validators"})).unwrap();
        let result = bridge.execute(&mut app, request, true).unwrap();
        assert_eq!(result["catalog_only"], true);
        let rows = result["validators"].as_array().unwrap();
        let ids = rows
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(ids.len(), rows.len());
        for existing in ketchup_application::validation::assistant_validator_catalog() {
            let row = rows.iter().find(|row| row["id"] == existing["id"]).unwrap();
            assert_eq!(row["checks"], existing["checks"]);
            assert_eq!(row["required_roles"], existing["required_roles"]);
            assert_eq!(
                row["run"]["arguments"]["validators"],
                json!([existing["id"]])
            );
        }
        for id in [
            "program_geometry",
            "snap_fit",
            "motion",
            "assembly_path",
            "tool_access",
        ] {
            assert!(ids.contains(id));
        }
        for row in rows {
            assert!(!row["required_inputs"].as_array().unwrap().is_empty());
            assert!(!row["limitations"].as_array().unwrap().is_empty());
            assert_eq!(row["run"]["tool"], "program");
            assert_eq!(row["run"]["arguments"]["action"], "validate");
        }
        assert_eq!(app.document.current().scene_query(), before);
        assert_eq!((app.undo_step_count(), app.redo_step_count()), history);
        assert_eq!(LiveBridge::selection(&app), selection);
        assert_eq!(app.document.current_rule_program(), owner.as_ref());
    }
}

fn source(drilled: bool) -> RuleProgramSource {
    RuleProgramSource {
        variants: Default::default(),
        file_name: "validation.star".into(),
        source: format!(
            "p=box('bottom',(100,100,18))\n{}\nq=box('shelf',(100,100,18),at=(0,0,668))\nexpect_gap(p,q,650)\n",
            if drilled {
                "hole(p,'z-',at=(50,50),diameter=8,depth=12)"
            } else {
                ""
            }
        ),
        overrides: BTreeMap::new(),
    }
}

/// Review run 2057: the whole way of a value no parameter takes, given by apply or
/// left behind by a patch that renames its parameter: both apply, neither passes.
#[test]
fn a_value_no_parameter_takes_applies_and_does_not_pass() {
    const SEAT: &str = "W = param('width', 300, min = 100, max = 600)\nbox('seat', (W, 100, 20), grounded = True)\n";
    let (mut app, mut bridge) = setup();
    app.new_document();
    let apply = |given: &[(&str, f64)]| Request::ApplyProgram {
        source_folder: None,
        expected: None,
        source: SEAT.into(),
        overrides: Some(
            (given.iter())
                .map(|(name, value)| ((*name).to_owned(), *value))
                .collect(),
        ),
        file_name: Some("seat.star".into()),
        replace_document: true,
    };
    let validated = |bridge: &mut LiveBridge, app: &KetchupApp| {
        let cancelled = Arc::new(AtomicBool::new(false));
        let result = bridge
            .validate_program(app, None, cancelled, None, None)
            .unwrap();
        assert_eq!(result["geometry_evaluated"], true, "{result}");
        result["validation"].clone()
    };
    let named = |validation: &Value| {
        let found = &validation["unused_overrides"]["values"][0]["found"];
        found.as_str().unwrap_or_default().to_owned()
    };

    let applied = bridge
        .execute(&mut app, apply(&[("widht", 500.)]), false)
        .unwrap();
    let said = "the program has no parameter widht; did you mean width?";
    assert_eq!(named(&applied["validation"]), said, "{applied:#}");
    let open = validated(&mut bridge, &app);
    assert_eq!(open["state"], "incomplete", "{open:#}");
    assert_eq!(named(&open), said);

    bridge
        .execute(&mut app, apply(&[("width", 500.)]), false)
        .unwrap();
    let passed = validated(&mut bridge, &app);
    assert_eq!(passed["state"], "passed", "{passed:#}");
    assert_eq!(passed["unused_overrides"], Value::Null);

    // The patch keeps the stored 500, which nothing takes any more.
    let renamed = Request::PatchProgram {
        expected: app.live_bridge_stamp(),
        edits: vec![program_access::SourceEdit {
            old: "'width'".into(),
            new: "'breadth'".into(),
        }],
    };
    bridge.execute(&mut app, renamed, false).unwrap();
    let open = validated(&mut bridge, &app);
    assert_eq!(open["state"], "incomplete", "{open:#}");
    assert_eq!(
        named(&open),
        "the program has no parameter width; it has breadth"
    );
}

#[test]
fn program_validation_is_read_only_and_keeps_exact_coverage_after_removing_holes() {
    let (mut app, mut bridge) = setup();
    app.new_document();
    for drilled in [true, false] {
        let program = source(drilled);
        app.apply_program_source(program.clone(), false).unwrap();
        let snapshot = app.document.current();
        let id = snapshot.occurrences().next().unwrap().id();
        app.selection.select_occurrence(id, true);
        let before = app.live_bridge_stamp();
        let history = (app.undo_step_count(), app.redo_step_count());
        let selection = LiveBridge::selection(&app);
        let result = bridge
            .validate_program(
                &app,
                Some(before.clone()),
                Arc::new(AtomicBool::new(false)),
                None,
                None,
            )
            .unwrap();
        assert_eq!(result["canonical_mutation"], false);
        assert_eq!(result["validation_only"], true);
        assert_eq!(result["geometry_evaluated"], true, "{result}");
        assert_eq!(result["exact_collisions"]["state"], "verified", "{result}");
        if drilled {
            assert_eq!(
                result["exact_collisions"]["measurements"][0]["distance_mm"], 650.0,
                "{result}"
            );
        }
        assert_eq!(app.document.current().scene_query(), snapshot.scene_query());
        assert_eq!(app.document.current_rule_program(), Some(&program));
        assert_eq!(app.live_bridge_stamp(), before);
        assert_eq!((app.undo_step_count(), app.redo_step_count()), history);
        assert_eq!(LiveBridge::selection(&app), selection);
    }
}

#[test]
fn requested_motion_finds_hidden_path_collision_without_editing() {
    let _turn = integration_support::file_turn();
    let (mut app, mut bridge) = setup();
    app.new_document();
    let source = RuleProgramSource { variants: Default::default(), file_name: "motion.star".into(), source: "a=box('a',(2,2,2),at=(-100,0,0))\nb=box('b',(2,2,2))\nbox('obstacle',(2,2,2),at=(10,0,0))\njoint(a,b,kind='motion',name='travel',motion=slide((1,0,0),0,20))".into(), overrides: BTreeMap::new() };
    app.apply_program_source(source.clone(), false).unwrap();
    let before = app.document.current().scene_query();
    let history = (app.undo_step_count(), app.redo_step_count());
    for (to, state) in [(3., "passed"), (20., "failed"), (21., "incomplete")] {
        let request = serde_json::from_value(
            json!({"method":"validate_program","motion":{"name":"travel","from":0,"to":to}}),
        )
        .unwrap();
        let result = bridge.execute(&mut app, request, false).unwrap();
        assert_eq!(result["validation"]["motion"]["state"], state, "{result}");
        assert_eq!(result["validation"]["state"], state, "{result}");
        assert_eq!(app.document.current().scene_query(), before);
        assert_eq!((app.undo_step_count(), app.redo_step_count()), history);
        assert_eq!(app.document.current_rule_program(), Some(&source));
    }
}

/// Review run 1781: a sliding part ran into another on its declared way, no
/// condition covered it, and the summary passed without a word of it.
#[test]
fn a_declared_travel_that_was_not_checked_is_named() {
    let _turn = integration_support::file_turn();
    let (mut app, mut bridge) = setup();
    app.new_document();
    let base = "a=box('a',(2,2,2),at=(-100,0,0))\nb=box('b',(2,2,2))\nbox('obstacle',(2,2,2),at=(10,0,0))\nc=box('c',(2,2,2),at=(0,50,0))\njoint(a,b,kind='motion',name='travel',motion=slide((1,0,0),0,20))\njoint(a,c,kind='motion',name='lift',motion=slide((0,0,1),0,5))\n";
    let open = |motion: &str, end: f64, checked: Value| json!({"motion": motion, "unit": "mm", "travel": [0.0, end], "checked": checked});
    let lift = open("lift", 5.0, json!([]));
    let ask = |name: &str, to: f64| json!({"name": name, "from": 0, "to": to});
    for (conditions, asked, state, left) in [
        (
            "",
            Value::Null,
            "passed",
            vec![open("travel", 20.0, json!([])), lift.clone()],
        ),
        // One of two motions, and the first part of a travel only.
        (
            "expect_motion('lift')\nexpect_motion('travel',end=3)",
            Value::Null,
            "passed",
            vec![open("travel", 20.0, json!([[0.0, 3.0]]))],
        ),
        (
            "expect_motion('travel')",
            Value::Null,
            "failed",
            vec![lift.clone()],
        ),
        // What the call itself checks.
        (
            "",
            ask("travel", 3.0),
            "passed",
            vec![open("travel", 20.0, json!([[0.0, 3.0]])), lift.clone()],
        ),
        ("", ask("travel", 20.0), "failed", vec![lift.clone()]),
        // Outside the limits nothing is checked.
        (
            "",
            ask("lift", 6.0),
            "incomplete",
            vec![open("travel", 20.0, json!([])), lift.clone()],
        ),
        (
            "expect_motion('travel',end=3)",
            ask("lift", 5.0),
            "passed",
            vec![open("travel", 20.0, json!([[0.0, 3.0]]))],
        ),
        (
            "expect_motion('travel',end=3)\nexpect_motion('lift')",
            ask("travel", 20.0),
            "failed",
            vec![],
        ),
    ] {
        let source = RuleProgramSource {
            variants: Default::default(),
            file_name: "travel.star".into(),
            source: format!("{base}{conditions}\n"),
            overrides: BTreeMap::new(),
        };
        app.apply_program_source(source, false).unwrap();
        let mut request = json!({"method":"validate_program"});
        if !asked.is_null() {
            request["motion"] = asked.clone();
        }
        let request = serde_json::from_value(request).unwrap();
        let result = bridge.execute(&mut app, request, false).unwrap();
        let validation = &result["validation"];
        let case = format!("{conditions:?} {asked}: {validation:#}");
        assert_eq!(validation["state"], state, "{case}");
        let named = validation["not_assessed"].as_array().unwrap();
        assert_eq!(
            named.contains(&json!("motion_travel")),
            !left.is_empty(),
            "{case}"
        );
        let travel = &validation["motion_travel"];
        if left.is_empty() {
            assert_eq!(*travel, Value::Null, "{case}");
        } else {
            assert_eq!(travel["state"], "not_assessed", "{case}");
            assert_eq!(travel["motion_count"], left.len(), "{case}");
            assert_eq!(travel["motions"], json!(left), "{case}");
            let missing = travel["missing"].as_str().unwrap();
            assert!(missing.contains("expect_motion"), "{case}");
        }
    }
}

#[test]
fn program_validation_does_not_publish_results_for_a_replaced_document() {
    let (mut app, mut bridge) = setup();
    app.new_document();
    app.apply_program_source(source(true), false).unwrap();
    let before = app.live_bridge_stamp();
    let (reply, response) = mpsc::sync_channel(1);
    let (sender, receiver) = mpsc::sync_channel(1);
    let cancelled = Arc::new(AtomicBool::new(false));
    let job = ProgramValidationJob {
        id: 1,
        reply,
        cancelled: cancelled.clone(),
        before,
        started: Instant::now(),
        receiver,
    };
    app.new_document();
    let snapshot = app.document.current();
    sender
        .send(Ok((
            json!({"geometry_evaluated": true}),
            ketchup_program::run("test.star", &source(true).source, &BTreeMap::new())
                .unwrap()
                .1,
        )))
        .unwrap();
    bridge.poll_program_validation(&app, &egui::Context::default(), job);
    let reply = response.try_recv().unwrap();
    assert!(!reply.ok);
    assert!(cancelled.load(Ordering::Acquire));
    assert_eq!(app.document.current().scene_query(), snapshot.scene_query());
    assert!(app.document.current_rule_program().is_none());
    assert_eq!(app.undo_step_count(), 0);
}

#[test]
fn requested_document_checks_use_program_metadata_and_never_mutate_or_detach() {
    let _turn = integration_support::file_turn();
    let (mut app, mut bridge) = setup();
    app.new_document();
    for (material, state) in [
        ("steel", "passed"),
        ("engineered_wood", "failed"),
        ("unknown", "incomplete"),
    ] {
        let source = RuleProgramSource {
            variants: Default::default(),
            file_name: "structural.star".into(),
            source: format!(
                "box('shelf',(1000,300,20),material='{material}',attributes={{'classification:ketchup.validator-role.v1':'physics.beam.xy'}})"
            ),
            overrides: BTreeMap::new(),
        };
        app.apply_program_source(source.clone(), false).unwrap();
        let before = app.document.current();
        let history = (app.undo_step_count(), app.redo_step_count());
        let selection = LiveBridge::selection(&app);
        let request = serde_json::from_value(
            json!({"method":"validate_program", "validators":["beam_deflection"]}),
        )
        .unwrap();
        let result = bridge.execute(&mut app, request, false).unwrap();
        assert_eq!(result["validation"]["state"], state, "{result:#}");
        let check = &result["validation"]["document_checks"]["beam_deflection"];
        assert_eq!(
            check["state"],
            if state == "incomplete" {
                "not_evaluated"
            } else {
                state
            }
        );
        if material != "unknown" {
            assert_eq!(check["evaluations"][0]["material"], material);
            assert_eq!(check["evaluations"][0]["span_mm"], 1000.0);
        }
        assert_eq!(app.document.current().scene_query(), before.scene_query());
        assert_eq!(
            app.document.current().canonical_digest(),
            before.canonical_digest()
        );
        assert_eq!(app.document.current_rule_program(), Some(&source));
        assert_eq!((app.undo_step_count(), app.redo_step_count()), history);
        assert_eq!(LiveBridge::selection(&app), selection);
    }
    for names in [vec![], vec!["not_a_validator".to_owned()]] {
        let result = bridge
            .validate_program(
                &app,
                None,
                Arc::new(AtomicBool::new(false)),
                Some(names),
                None,
            )
            .unwrap();
        assert_eq!(result["validation"]["state"], "incomplete", "{result:#}");
        assert_ne!(
            result["validation"]["document_checks"]["selection_error"],
            Value::Null
        );
    }
}

#[test]
fn program_validation_reports_preexisting_box_collisions() {
    let (mut app, mut bridge) = setup();
    app.new_document();
    let mut program = source(false);
    program.source = "box('a',(10,10,10))\nbox('b',(10,10,10),at=(5,0,0))\n".into();
    app.apply_program_source(program, false).unwrap();
    let result = bridge
        .validate_program(&app, None, Arc::new(AtomicBool::new(false)), None, None)
        .unwrap();
    assert_eq!(result["exact_collisions"]["state"], "verified", "{result}");
    assert_eq!(result["exact_collisions"]["collisions"], 1, "{result}");
    assert_eq!(result["report"]["ok"], false, "{result}");
}

/// With exact solids and all else verified, a recess the declared tools were
/// not checked against still keeps the validation from passing, and one that
/// does not keep to what `workshop()` declares fails it (run 1726).
#[test]
fn validation_names_the_part_the_declared_tools_were_not_checked_against() {
    let _turn = integration_support::file_turn();
    let (mut app, mut bridge) = setup();
    app.new_document();
    let head =
        "workshop(drills=[(5,40)],cutters=[(8,20)],min_wall=4)\np=box('plate',(200,100,18))\n";
    for (recess, state, tools) in [
        (
            "hole(p,'z+',at=(50,50),diameter=5,depth=10)",
            "passed",
            "checked",
        ),
        (
            "hole(p,'z+',at=(50,4.5),diameter=5,depth=10)",
            "failed",
            "failed",
        ),
        (
            "subtract(p,box('t',(60,40,10),at=(50,30,9),tool=True))",
            "incomplete",
            "not_verified",
        ),
    ] {
        let mut program = source(false);
        program.source = format!("{head}{recess}\n");
        app.apply_program_source(program, false).unwrap();
        let result = bridge
            .validate_program(&app, None, Arc::new(AtomicBool::new(false)), None, None)
            .unwrap();
        assert_eq!(
            result["exact_collisions"]["state"], "verified",
            "{result:#}"
        );
        let validation = &result["validation"];
        assert_eq!(validation["state"], state, "{result:#}");
        assert_eq!(validation["workshop_tools"]["state"], tools, "{result:#}");
        let named = validation["workshop_tools"]["parts"][0] == "plate";
        assert_eq!(named, tools == "not_verified", "{result:#}");
    }
}

#[test]
fn an_impossible_join_remains_editable_without_fabricated_holes_or_hardware() {
    let _turn = integration_support::file_turn();
    let (mut app, mut bridge) = setup();
    app.new_document();
    let mut program = source(false);
    program.source =
        "a=box('a',(100,100,18))\nb=box('b',(18,100,80),at=(0,0,18))\ndowels(a,b,count=30)\n"
            .into();
    let undo = app.undo_step_count();
    app.apply_program_source(program.clone(), false).unwrap();
    assert_eq!(app.undo_step_count(), undo + 1);
    assert_eq!(app.document.current().scene_query().len(), 2);
    let result = bridge
        .validate_program(&app, None, Arc::new(AtomicBool::new(false)), None, None)
        .unwrap();
    assert_eq!(result["validation"]["program"]["state"], "accepted");
    assert_eq!(result["validation"]["state"], "failed");
    assert_eq!(result["validation"]["joints_and_holes"]["holes"], 0);
    assert!(
        result["report"]["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["kind"] == "program_condition_failed")
    );
    let unfinished = app.document.current().scene_query();
    program.source = program.source.replace("count=30", "count=2,margin=20");
    app.apply_program_source(program, false).unwrap();
    let repaired = bridge
        .validate_program(&app, None, Arc::new(AtomicBool::new(false)), None, None)
        .unwrap();
    assert_eq!(repaired["validation"]["joints_and_holes"]["holes"], 4);
    assert_eq!(repaired["report"]["errors"], 0, "{repaired}");
    bridge
        .execute(&mut app, Request::Undo { expected: None }, false)
        .unwrap();
    assert_eq!(app.document.current().scene_query(), unfinished);
}
