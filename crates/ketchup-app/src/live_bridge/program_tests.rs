use super::*;
use crate::ViewFlag;
use ketchup_model::document::ProfileSegment;
#[path = "program_exact_tests.rs"]
pub(super) mod exact_assemblies;
#[path = "program_hole_tests.rs"]
mod opposing_holes;
#[path = "program_provenance_tests.rs"]
mod provenance;
use ketchup_model::topology::TopologicalElementKind;

const TABLE: &str = include_str!("../../../../examples/programs/table.star");
const APRON: &str = "\napron = board(\"table/apron-front\", (WIDTH - 2 * (INSET + LEG), 20, 80), at = (INSET + LEG, INSET + 25, HEIGHT - 100))\ndowels(legs[0], apron, dowel = \"8x30\", margin = 15)\n";

fn apply(source: &str, replace_document: bool) -> Request {
    Request::ApplyProgram {
        source_folder: None,
        expected: None,
        source: source.to_owned(),
        overrides: Some(BTreeMap::new()),
        file_name: Some("table.star".to_owned()),
        replace_document,
    }
}

fn names(app: &KetchupApp) -> BTreeMap<String, u64> {
    app.document
        .current()
        .occurrences()
        .map(|occurrence| (occurrence.name().to_owned(), occurrence.id().0))
        .collect()
}

#[test]
fn program_groups_are_visible_and_editable_through_the_live_bridge() {
    let (mut app, mut bridge) = setup();
    let parts =
        "a=box(\"a\", (10,20,30), at=(100,200,300))\nb=box(\"b\", (20,30,40), at=(400,500,600))\n";
    let source = format!("{parts}g=group(\"inner\", [a])\ngroup(\"outer\", [g,b])");
    bridge
        .execute(&mut app, apply(&source, true), false)
        .unwrap();
    let before = names(&app);
    let read = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    let groups = read["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2);
    let inner = groups
        .iter()
        .find(|group| group["name"] == "inner")
        .unwrap();
    let outer = groups
        .iter()
        .find(|group| group["name"] == "outer")
        .unwrap();
    assert_eq!(inner["parent_group_id"], outer["group_id"]);
    assert_eq!(inner["occurrence_ids"], json!([before["a"]]));
    let tree = app.outliner_groups();
    assert_eq!(
        tree.iter()
            .map(|group| (group.name.as_str(), group.member_count))
            .collect::<BTreeMap<_, _>>(),
        BTreeMap::from([("inner", 1), ("outer", 2)]),
        "the parts of a subgroup count too"
    );
    let rows = app
        .outliner_query()
        .into_iter()
        .flat_map(|definition| definition.occurrences)
        .map(|part| (part.name, part.position))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(rows["a"], "100,200");
    assert_eq!(rows["b"], "400,500");
    let undo_steps = app.undo_step_count();
    bridge
        .execute(
            &mut app,
            apply(
                &source.replace("[a]", "[b]").replace("[g,b]", "[g,a]"),
                false,
            ),
            false,
        )
        .unwrap();
    assert_eq!(names(&app), before);
    assert_eq!(app.undo_step_count(), undo_steps + 1);
    bridge
        .execute(&mut app, Request::Undo { expected: None }, false)
        .unwrap();
    let restored = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    assert_eq!(restored["groups"], read["groups"]);
}

#[test]
fn program_components_expose_shared_definitions_and_distinct_member_paths() {
    let (mut app, mut bridge) = setup();
    let source = "a=box(\"a\", (20,30,40))\nc=component(\"assembly\", [a])\ninstance(\"second\", c, at=(200,0,0))";
    bridge
        .execute(&mut app, apply(source, true), false)
        .unwrap();
    let read = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    assert_eq!(read["components"].as_array().unwrap().len(), 1);
    assert_eq!(
        read["components"][0]["instances"].as_array().unwrap().len(),
        2
    );
    let parts = read["parts"].as_array().unwrap();
    let a = parts.iter().find(|part| part["name"] == "a").unwrap();
    let second = parts
        .iter()
        .find(|part| part["name"] == "second/a")
        .unwrap();
    assert_eq!(a["definition_id"], second["definition_id"]);
    assert!(a["definition_id"].is_number());
    assert!(a["occurrence_id"].is_null());
    assert_ne!(a["instance_path"], second["instance_path"]);
    assert!(!a["instance_path"].is_null());
    let tree = app.outliner_query();
    assert!(
        tree.iter()
            .any(|definition| definition.occurrences.len() == 2)
    );
    let undo = app.undo_step_count();
    bridge
        .execute(
            &mut app,
            apply(&source.replace("(200,0,0)", "(400,0,0)"), false),
            false,
        )
        .unwrap();
    assert_eq!(app.undo_step_count(), undo + 1);
    let moved = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    assert_eq!(moved["parts"], read["parts"]);
    assert_ne!(moved["components"], read["components"]);
    bridge
        .execute(&mut app, Request::Undo { expected: None }, false)
        .unwrap();
    let restored = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    assert_eq!(restored["components"], read["components"]);
    let expanded = format!("{source}\ninstance(\"third\", \"assembly\", at=(600,0,0))");
    bridge
        .execute(&mut app, apply(&expanded, false), false)
        .unwrap();
    let added = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    assert_eq!(
        added["components"][0]["instances"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        added["components"][0]["definition_id"],
        read["components"][0]["definition_id"]
    );
    for before in parts {
        let same = added["parts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|part| part["name"] == before["name"])
            .unwrap();
        assert_eq!(same, before);
    }
    assert!(
        app.outliner_query()
            .iter()
            .any(|definition| definition.occurrences.len() == 3)
    );
    let reduced = expanded.replace("instance(\"second\", c, at=(200,0,0))", "");
    bridge
        .execute(&mut app, apply(&reduced, false), false)
        .unwrap();
    let removed = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    assert_eq!(
        removed["components"][0]["instances"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(
        removed["parts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|part| part["name"] != "second/a")
    );
    bridge
        .execute(&mut app, Request::Undo { expected: None }, false)
        .unwrap();
    let undone = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    assert_eq!(undone["components"], added["components"]);
    assert_eq!(undone["parts"], added["parts"]);
}

#[test]
fn regrouping_component_members_updates_mcp_paths_in_one_undo_step() {
    let (mut app, mut bridge) = setup();
    let source = "a=box(\"a\", (20,30,40))\nb=box(\"b\", (20,30,10), at=(0,0,40))\ng=group(\"inner\",[a])\nc=component(\"assembly\",[g,b])\ninstance(\"second\",c,at=(200,0,0))";
    bridge
        .execute(&mut app, apply(source, true), false)
        .unwrap();
    let before = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    let undo = app.undo_step_count();
    let changed = source.replace("[a]", "[b]").replace("[g,b]", "[g,a]");
    bridge
        .execute(&mut app, apply(&changed, false), false)
        .unwrap();
    assert_eq!(app.undo_step_count(), undo + 1);
    let after = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    assert_eq!(after["source"], changed);
    assert_eq!(
        after["components"][0]["definition_id"],
        before["components"][0]["definition_id"]
    );
    assert_eq!(
        after["components"][0]["instances"],
        before["components"][0]["instances"]
    );
    let parts = after["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 4);
    for old in before["parts"].as_array().unwrap() {
        let part = parts
            .iter()
            .find(|part| part["name"] == old["name"])
            .unwrap();
        assert_eq!(part["definition_id"], old["definition_id"]);
        assert_ne!(part["instance_path"], old["instance_path"]);
        let path: InstancePath = serde_json::from_value(part["instance_path"].clone()).unwrap();
        let leaf = app.document.current().resolve_instance_path(&path).unwrap();
        assert_eq!(
            serde_json::to_value(leaf.definition_id).unwrap(),
            part["definition_id"]
        );
    }
    bridge
        .execute(&mut app, Request::Undo { expected: None }, false)
        .unwrap();
    let undone = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    assert_eq!(undone["parts"], before["parts"]);
    assert_eq!(undone["source"], source);
    bridge
        .execute(&mut app, Request::Redo { expected: None }, false)
        .unwrap();
    let redone = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    assert_eq!(redone["parts"], after["parts"]);
    assert_eq!(redone["source"], changed);
}

#[test]
fn shared_group_hierarchy_changes_update_mcp_paths_without_replacing_parts() {
    let (mut app, mut bridge) = setup();
    let source = "a=box(\"a\", (20,30,40))\nb=box(\"b\", (20,30,10), at=(0,0,40))\nc=component(\"assembly\",[a,b])\ninstance(\"second\",c,at=(200,0,0))";
    bridge
        .execute(&mut app, apply(source, true), false)
        .unwrap();
    let read = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    let original_scene = app.document.current().scene_query();
    let undo = app.undo_step_count();
    let nested = source.replace(
        "c=component(\"assembly\",[a,b])",
        "g=group(\"inner\",[a])\nh=group(\"wrapper\",[g,b])\nc=component(\"assembly\",[h])",
    );
    bridge
        .execute(&mut app, apply(&nested, false), false)
        .unwrap();
    assert_eq!(app.undo_step_count(), undo + 1);
    let after = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    assert_eq!(
        after["components"][0]["instances"],
        read["components"][0]["instances"]
    );
    let snapshot = app.document.current();
    assert_eq!(snapshot.local_groups().count(), 2);
    let groups = after["components"][0]["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2);
    let inner = groups
        .iter()
        .find(|group| group["name"] == "inner")
        .unwrap();
    let wrapper = groups
        .iter()
        .find(|group| group["name"] == "wrapper")
        .unwrap();
    assert_eq!(inner["parent_local_group_id"], wrapper["local_group_id"]);
    assert!(wrapper["parent_local_group_id"].is_null());
    let members = after["components"][0]["members"].as_array().unwrap();
    assert_eq!(members.len(), 2);
    assert_eq!(
        members.iter().find(|part| part["name"] == "a").unwrap()["parent_local_group_id"],
        inner["local_group_id"]
    );
    assert_eq!(
        members.iter().find(|part| part["name"] == "b").unwrap()["parent_local_group_id"],
        wrapper["local_group_id"]
    );
    for old in read["parts"].as_array().unwrap() {
        let part = after["parts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|part| part["name"] == old["name"])
            .unwrap();
        assert_eq!(part["definition_id"], old["definition_id"]);
        let path: InstancePath = serde_json::from_value(part["instance_path"].clone()).unwrap();
        assert_ne!(part["instance_path"], old["instance_path"]);
        let resolved = snapshot.resolve_instance_path(&path).unwrap();
        assert_eq!(
            serde_json::to_value(resolved.definition_id).unwrap(),
            part["definition_id"]
        );
    }
    let second = snapshot
        .occurrences()
        .find(|item| item.name() == "second")
        .unwrap()
        .id();
    assert!(app.enter_occurrence_context(InstancePath::root(second)));
    let rows = app
        .outliner_query()
        .into_iter()
        .flat_map(|definition| definition.occurrences)
        .map(|part| part.name)
        .collect::<BTreeSet<_>>();
    assert_eq!(
        rows,
        BTreeSet::from(["a".to_owned(), "b".to_owned(), "second".to_owned()])
    );
    bridge
        .execute(&mut app, Request::Undo { expected: None }, false)
        .unwrap();
    assert_eq!(app.document.current().scene_query(), original_scene);
    bridge
        .execute(&mut app, Request::Redo { expected: None }, false)
        .unwrap();
    assert_eq!(app.document.current().scene_query(), snapshot.scene_query());
    bridge
        .execute(&mut app, apply(source, false), false)
        .unwrap();
    let flat = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    assert_eq!(flat["parts"], read["parts"]);
    assert_eq!(flat["components"][0]["groups"], json!([]));
    assert!(
        flat["components"][0]["members"]
            .as_array()
            .unwrap()
            .iter()
            .all(|member| member["parent_local_group_id"].is_null())
    );
    assert_eq!(app.document.current().scene_query(), original_scene);
    assert_eq!(app.document.current().local_groups().count(), 0);
}

#[test]
fn ai_reads_and_edits_the_window_program_in_one_call_each() {
    let (mut app, mut bridge) = setup();
    let manual = app.live_bridge_stamp();

    assert_eq!(
        bridge.execute(&mut app, apply(TABLE, false), false),
        Err("program_rejected")
    );
    assert_eq!(
        take_error_details().unwrap()["details"]["program_code"],
        "not_program_document"
    );
    assert_eq!(app.live_bridge_stamp(), manual);
    let empty = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    assert!(empty["source"].is_null());

    let created = bridge.execute(&mut app, apply(TABLE, true), false).unwrap();
    assert_eq!(created["change"], "created", "{created}");
    assert_eq!(created["parts"], 5);
    assert_eq!(created["report"]["ok"], true);
    assert_eq!(created["report"]["relations_total"], 4, "{created}");
    assert_eq!(created["report"]["relations"][0]["kind"], "contact");
    assert_eq!(
        created["report"]["relations"][0]["faces"],
        serde_json::json!(["z-", "z+"])
    );
    let table = names(&app);
    let undo_steps = app.undo_step_count();

    let program = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    assert_eq!(program["source"], TABLE);
    let leg = program["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|part| part["name"] == "table/leg-back-left")
        .unwrap();
    assert_eq!(leg["occurrence_id"], table["table/leg-back-left"]);
    assert_eq!(leg["lines"], json!([[13, 13], [17, 17]]));

    let with_apron = format!("{TABLE}{APRON}");
    let added = bridge
        .execute(&mut app, apply(&with_apron, false), false)
        .unwrap();
    assert_eq!(added["change"], "incremental", "{added}");
    assert_eq!(added["added"][0]["name"], "table/apron-front");
    assert_eq!(added["undo_steps"], undo_steps + 1);
    let after = names(&app);
    assert!(table.iter().all(|(name, id)| after[name] == *id));
    assert_eq!(after.len(), 6);

    let unchanged = bridge
        .execute(&mut app, apply(&with_apron, false), false)
        .unwrap();
    assert_eq!(unchanged["change"], "unchanged");
    assert_eq!(unchanged["undo_steps"], undo_steps + 1);

    let before_error = app.live_bridge_stamp();
    assert_eq!(
        bridge.execute(
            &mut app,
            apply(&format!("{with_apron}board(\"broken\", (1, 2)\n"), false),
            false
        ),
        Err("program_rejected")
    );
    let details = take_error_details().unwrap();
    assert_eq!(details["details"]["published"], false);
    assert_eq!(details["target"], "program");
    assert!(
        details["reason"]
            .as_str()
            .unwrap()
            .contains("table.star:21:"),
        "{details}"
    );
    assert_eq!(app.live_bridge_stamp(), before_error);

    // Review 2026-10-09 (P3): a long message lost its end, where the cause is.
    assert_eq!(
        bridge.execute(
            &mut app,
            apply(
                &format!("{with_apron}fail(\"x\" * 6000 + \" the real \" + \"cause\")\n"),
                false
            ),
            false
        ),
        Err("program_rejected")
    );
    let reason = take_error_details().unwrap()["reason"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(reason.contains("the real cause"), "{reason}");
    assert!(reason.chars().count() < 4100, "{}", reason.chars().count());

    bridge
        .execute(&mut app, Request::Undo { expected: None }, false)
        .unwrap();
    assert_eq!(names(&app), table);
    assert_eq!(app.document.current_rule_program().unwrap().source, TABLE);
}

#[test]
fn hiding_a_program_tag_through_mcp_keeps_the_program_and_hides_the_roof() {
    let (mut app, mut bridge) = setup();
    let source = "wall = box(\"wall\", (3000, 150, 2500), tags = [\"koncept\", \"steny\"])\n\
        roof = box(\"roof\", (3200, 3200, 200), at = (-100, -100, 2500))\n\
        tag(group(\"top\", [roof]), [\"koncept\", \"strecha\"])\n";
    bridge
        .execute(&mut app, apply(source, true), false)
        .unwrap();
    let summary = bridge
        .execute(&mut app, Request::Summary {}, false)
        .unwrap();
    let tags = summary["tags"].as_array().unwrap();
    assert_eq!(summary["counts"]["tags"], 3, "{summary}");
    assert!(tags.iter().all(|tag| tag["visible"] == true));
    let roof_tag = tags
        .iter()
        .find(|tag| tag["name"]["text"] == "strecha")
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let parts = names(&app);
    let roof = OccurrenceId(parts["roof"]);
    let wall = OccurrenceId(parts["wall"]);
    assert_eq!(
        app.document
            .current()
            .occurrence(roof)
            .unwrap()
            .tags()
            .len(),
        2
    );

    let hide = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::SetTagVisibility {
            tag_id: roof_tag,
            visible: false,
        }],
    };
    let proposed = bridge
        .execute(
            &mut app,
            Request::Propose {
                expected: None,
                selection: None,
                program: hide.clone(),
            },
            false,
        )
        .unwrap();
    assert_eq!(proposed["detaches_program"], false);
    let hidden = bridge
        .execute(
            &mut app,
            Request::ApplyAndVerify {
                expected: None,
                selection: None,
                program: hide,
                validators: Vec::new(),
                timeout_ms: 60_000,
                save: None,
                strict: true,
            },
            false,
        )
        .unwrap();
    assert_eq!(hidden["program_detached"], false, "{hidden}");
    let snapshot = app.document.current();
    assert_eq!(snapshot.occurrence_effectively_visible(roof), Some(false));
    assert_eq!(snapshot.occurrence_effectively_visible(wall), Some(true));
    assert_eq!(app.document.current_rule_program().unwrap().source, source);

    // Re-applying the program leaves the user's hidden layer hidden.
    let edited = source.replace("2500))", "2600))");
    bridge
        .execute(&mut app, apply(&edited, false), false)
        .unwrap();
    let snapshot = app.document.current();
    assert!(!snapshot.tag(TagId(roof_tag)).unwrap().visible());
    assert_eq!(snapshot.occurrence_effectively_visible(roof), Some(false));
}

#[test]
fn tag_visibility_through_mcp_is_one_undo_step_without_validation() {
    let (mut app, mut bridge) = setup();
    let source = "wall = box(\"wall\", (3000, 150, 2500), tags = [\"koncept\"])\n\
        roof = box(\"roof\", (3200, 3200, 200), at = (-100, -100, 2500), tags = [\"koncept\", \"strecha\"])\n";
    bridge
        .execute(&mut app, apply(source, true), false)
        .unwrap();
    let toggle = |name: &str, visible: bool| Request::TagVisibility {
        expected: None,
        name: name.into(),
        visible,
    };
    let roof = OccurrenceId(names(&app)["roof"]);
    let undo_steps = app.undo_step_count();
    let hidden = bridge
        .execute(&mut app, toggle("strecha", false), false)
        .unwrap();
    assert_eq!(hidden["changed"], true, "{hidden}");
    assert_eq!(hidden["program_owned"], true, "{hidden}");
    assert_eq!(
        app.document.current().occurrence_effectively_visible(roof),
        Some(false)
    );
    assert_eq!(app.undo_step_count(), undo_steps + 1);
    let again = bridge
        .execute(&mut app, toggle("strecha", false), false)
        .unwrap();
    assert_eq!(again["changed"], false, "{again}");
    assert_eq!(app.undo_step_count(), undo_steps + 1);
    assert_eq!(
        bridge.execute(&mut app, toggle("missing", true), false),
        Err("entity_not_found")
    );
    bridge
        .execute(&mut app, Request::Undo { expected: None }, false)
        .unwrap();
    assert_eq!(
        app.document.current().occurrence_effectively_visible(roof),
        Some(true)
    );
    assert_eq!(app.document.current_rule_program().unwrap().source, source);
}

/// Měchenice MECH-11: a Viewer export through MCP was refused with "No shared saved
/// scene… tick Viewer", and save_view could not tick it. viewer=true shares the view as a
/// Viewer scene, viewer=false leaves it out, unset keeps it as it is, and saved_views
/// says which views are shared; each save is still one Undo step.
#[test]
fn save_view_shares_a_view_with_the_viewer_or_leaves_it_out() {
    let (mut app, mut bridge) = setup();
    bridge
        .execute(
            &mut app,
            apply("wall = box(\"wall\", (3000, 150, 2500))\n", true),
            false,
        )
        .unwrap();
    let save = |name: &str, viewer| Request::SaveView {
        expected: None,
        name: name.into(),
        viewer,
    };
    let shared =
        |app: &KetchupApp| app.viewer_export_scenes(&app.stored_viewer_settings().unwrap());
    let listed = bridge
        .execute(&mut app, save("Draft", None), false)
        .unwrap();
    assert_eq!(
        listed["saved_views"][0]["viewer"], true,
        "a new view is a Viewer scene until one is picked: {listed}"
    );
    let undo_steps = app.undo_step_count();
    bridge
        .execute(&mut app, save("Draft", Some(false)), false)
        .unwrap();
    assert!(
        shared(&app).is_empty(),
        "a view left out is no Viewer scene"
    );
    let listed = bridge
        .execute(&mut app, save("Situation", Some(true)), false)
        .unwrap();
    assert_eq!(app.undo_step_count(), undo_steps + 2);
    assert_eq!(listed["saved_views"][0]["viewer"], false, "{listed}");
    assert_eq!(listed["saved_views"][1]["viewer"], true, "{listed}");
    let situation = app.saved_view_id("Situation").unwrap();
    assert_eq!(shared(&app), [situation]);
    let listed = bridge
        .execute(&mut app, save("Situation", None), false)
        .unwrap();
    assert_eq!(listed["saved_views"][1]["viewer"], true, "{listed}");
    assert_eq!(shared(&app), [situation]);
    bridge
        .execute(&mut app, save("Situation", Some(false)), false)
        .unwrap();
    assert!(shared(&app).is_empty());

    // Unreadable Viewer settings refuse viewer by name and save nothing; a save without
    // viewer still works and lists viewer as unknown.
    let corrupt = b"{\"scenes\": 7".to_vec();
    app.file.container_data.set_extension(
        ketchup_model::persistence::ExtensionEntry::new(
            "org.ketchup.viewer",
            "sharing-v1.json",
            false,
            corrupt,
        )
        .unwrap(),
    );
    let undo_steps = app.undo_step_count();
    assert_eq!(
        bridge.execute(&mut app, save("Late", Some(true)), false),
        Err("viewer_settings_unreadable")
    );
    assert_eq!(app.saved_view_id("Late"), None);
    assert_eq!(app.undo_step_count(), undo_steps);
    let listed = bridge.execute(&mut app, save("Late", None), false).unwrap();
    assert_eq!(listed["saved_views"][2]["viewer"], Value::Null, "{listed}");
}

/// Review 2026-11-04 P3 GUI: save_view passed over Viewer settings that
/// could not keep the choice and answered as if the view were left out.
/// Settings it can read but not store (a note with a NUL character) save the
/// view and say the choice was not kept.
#[test]
fn save_view_says_when_the_viewer_settings_cannot_keep_its_choice() {
    let (mut app, mut bridge) = setup();
    bridge
        .execute(
            &mut app,
            apply("wall = box(\"wall\", (3000, 150, 2500))\n", true),
            false,
        )
        .unwrap();
    app.file.container_data.set_extension(
        ketchup_model::persistence::ExtensionEntry::new(
            "org.ketchup.viewer",
            "sharing-v1.json",
            false,
            br#"{"definition_notes":{"1":"a\u0000b"}}"#.to_vec(),
        )
        .unwrap(),
    );
    assert!(app.stored_viewer_settings().is_ok());
    let listed = bridge
        .execute(
            &mut app,
            Request::SaveView {
                expected: None,
                name: "Draft".into(),
                viewer: Some(false),
            },
            false,
        )
        .unwrap();
    assert!(app.saved_view_id("Draft").is_some());
    assert_eq!(listed["saved_views"][0]["viewer"], true, "{listed}");
    assert!(listed["viewer_not_stored"].is_string(), "{listed}");
}

#[test]
fn saved_views_through_mcp_keep_the_program_and_survive_save_and_open() {
    let (mut app, mut bridge) = setup();
    let source = "wall = box(\"wall\", (3000, 150, 2500), tags = [\"koncept\"])\n\
        roof = box(\"roof\", (3200, 3200, 200), at = (-100, -100, 2500), tags = [\"koncept\", \"strecha\"])\n";
    bridge
        .execute(&mut app, apply(source, true), false)
        .unwrap();
    let save = |name: &str| Request::SaveView {
        expected: None,
        name: name.into(),
        viewer: None,
    };
    let show = |name: &str| Request::ShowView {
        expected: None,
        name: name.into(),
    };
    bridge.execute(&mut app, save("Koncept"), false).unwrap();
    let roof_tag = app
        .document
        .current()
        .tags()
        .find(|tag| tag.name() == "strecha")
        .unwrap()
        .id();
    assert!(app.set_tag_visibility(roof_tag, false));
    app.view.set(ViewFlag::Xray, true);
    let listed = bridge
        .execute(&mut app, save("Bez strechy"), false)
        .unwrap();
    assert_eq!(listed["saved_views"][1]["hidden_tags"], json!(["strecha"]));
    assert_eq!(
        listed["saved_views"][1]["style"],
        json!(["axes", "edges", "grid", "xray"])
    );

    let roof = OccurrenceId(names(&app)["roof"]);
    let shown = bridge.execute(&mut app, show("Koncept"), false).unwrap();
    assert_eq!(shown["program_owned"], true, "{shown}");
    assert_eq!(
        app.document.current().occurrence_effectively_visible(roof),
        Some(true)
    );
    assert!(!app.view.contains(ViewFlag::Xray));
    assert_eq!(app.document.current_rule_program().unwrap().source, source);
    assert_eq!(
        bridge.execute(&mut app, show("missing"), false),
        Err("entity_not_found")
    );

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("views.ketchup");
    assert_eq!(app.save_document_to_while(&path, || true), Ok(()));
    let (mut reopened, mut bridge) = setup();
    assert!(reopened.open_document_path(&path));
    let listed = bridge
        .execute(&mut reopened, Request::SavedViews { expected: None }, false)
        .unwrap();
    let names_of = listed["saved_views"]
        .as_array()
        .unwrap()
        .iter()
        .map(|view| view["name"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(names_of, ["Koncept", "Bez strechy"]);
    bridge
        .execute(&mut reopened, show("Bez strechy"), false)
        .unwrap();
    let roof = OccurrenceId(names(&reopened)["roof"]);
    assert_eq!(
        reopened
            .document
            .current()
            .occurrence_effectively_visible(roof),
        Some(false)
    );
    assert!(reopened.view.contains(ViewFlag::Xray));
    assert!(reopened.document.current_rule_program().is_some());
}

#[test]
fn the_house_switches_concept_and_construction_by_views_after_a_new_length() {
    let (mut app, mut bridge) = setup();
    let house = include_str!("../../tests/fixtures/small-house.star");
    bridge.execute(&mut app, apply(house, true), false).unwrap();
    let tag = |app: &KetchupApp, name: &str| {
        app.document
            .current()
            .tags()
            .find(|tag| tag.name() == name)
            .unwrap()
            .id()
    };
    let (concept, construction) = (tag(&app, "koncept"), tag(&app, "konštrukcia"));
    let view = |name: &str, hidden| {
        let name = name.to_owned();
        move |app: &mut KetchupApp, bridge: &mut LiveBridge| {
            app.set_tag_visibility(concept, hidden != concept);
            app.set_tag_visibility(construction, hidden != construction);
            bridge
                .execute(
                    app,
                    Request::SaveView {
                        expected: None,
                        name,
                        viewer: None,
                    },
                    false,
                )
                .unwrap();
        }
    };
    view("Koncept", construction)(&mut app, &mut bridge);
    view("Konštrukcia", concept)(&mut app, &mut bridge);

    let mut longer = apply(house, false);
    if let Request::ApplyProgram { overrides, .. } = &mut longer {
        overrides
            .get_or_insert_default()
            .insert("length".to_owned(), 7400.0);
    }
    bridge.execute(&mut app, longer, false).unwrap();
    for (shown, visible_prefix) in [("Koncept", "steny/"), ("Konštrukcia", "konštrukcia/")] {
        let result = bridge
            .execute(
                &mut app,
                Request::ShowView {
                    expected: None,
                    name: shown.into(),
                },
                false,
            )
            .unwrap();
        assert_eq!(result["program_owned"], true, "{result}");
        let snapshot = app.document.current();
        for (name, id) in names(&app) {
            let visible = snapshot.occurrence_effectively_visible(OccurrenceId(id));
            if name.starts_with("steny/") || name.starts_with("konštrukcia/") {
                assert_eq!(
                    visible,
                    Some(name.starts_with(visible_prefix)),
                    "{shown}: {name}"
                );
            }
        }
    }
    assert_eq!(
        app.document.current_rule_program().unwrap().overrides["length"],
        7400.0
    );
}

#[test]
fn a_section_through_mcp_cuts_only_the_viewport_and_is_kept_by_a_saved_view() {
    let (mut app, mut bridge) = setup();
    let source = "wall = box(\"wall\", (3000, 150, 2500), tags = [\"koncept\"])\n";
    bridge
        .execute(&mut app, apply(source, true), false)
        .unwrap();
    let section = |normal: Option<[f64; 3]>, offset_mm: Option<f64>| Request::Section {
        expected: None,
        normal,
        offset_mm,
    };
    let before = app.live_bridge_stamp();
    let cut = bridge
        .execute(
            &mut app,
            section(Some([0.0, 0.0, 2.0]), Some(1200.0)),
            false,
        )
        .unwrap();
    assert_eq!(
        cut["section"],
        json!({"normal":[0.0, 0.0, 1.0],"offset_mm":1200.0})
    );
    assert_eq!(cut["canonical_mutation"], false);
    assert_eq!(
        app.live_bridge_stamp(),
        before,
        "a cut must not touch the document"
    );
    assert_eq!(app.document.current_rule_program().unwrap().source, source);

    let saved = bridge
        .execute(
            &mut app,
            Request::SaveView {
                expected: None,
                name: "Rez".into(),
                viewer: None,
            },
            false,
        )
        .unwrap();
    assert_eq!(saved["saved_views"][0]["section"]["offset_mm"], 1200.0);

    let closed = bridge
        .execute(&mut app, section(None, None), false)
        .unwrap();
    assert_eq!(closed["section"], Value::Null);
    assert_eq!(app.section(), None);
    for invalid in [section(Some([0.0; 3]), Some(5.0)), section(None, Some(5.0))] {
        assert_eq!(
            bridge.execute(&mut app, invalid, false),
            Err("invalid_section")
        );
    }

    bridge
        .execute(
            &mut app,
            Request::ShowView {
                expected: None,
                name: "Rez".into(),
            },
            false,
        )
        .unwrap();
    let restored = app.section().expect("the saved view restores its cut");
    assert!((restored.signed_distance([0.0, 0.0, 1200.0])).abs() < 1e-9);
}

#[test]
fn a_typed_move_of_a_program_part_is_proposed_and_committed_into_the_program() {
    let (mut app, mut bridge) = setup();
    bridge.execute(&mut app, apply(TABLE, true), false).unwrap();
    let leg = names(&app)["table/leg-back-left"];
    let steps = app.undo_step_count();
    let move_leg = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::Transform {
            selector: AssistantCadEntitySelector::Occurrences {
                occurrence_ids: vec![leg],
            },
            translation_mm: [5.0, 0.0, 0.0],
            rotation: None,
        }],
    };
    let proposed = bridge
        .execute(
            &mut app,
            Request::Propose {
                expected: None,
                selection: None,
                program: move_leg,
            },
            false,
        )
        .unwrap();
    assert_eq!(proposed["detaches_program"], false, "{proposed}");
    let committed = bridge
        .execute(
            &mut app,
            Request::Commit {
                expected: None,
                proposal_id: proposed["proposal_id"].as_u64().unwrap(),
            },
            false,
        )
        .unwrap();
    assert_eq!(committed["program_detached"], false, "{committed}");
    assert_eq!(committed["undo_steps"], steps + 1, "{committed}");
    // The leg is placed by an expression, so the move follows the program.
    assert_eq!(
        app.document.current_rule_program().unwrap().source,
        format!("{TABLE}move(\"table/leg-back-left\", by=(5, 0, 0))\n")
    );
    bridge
        .execute(&mut app, Request::Undo { expected: None }, false)
        .unwrap();
    assert_eq!(app.document.current_rule_program().unwrap().source, TABLE);
}

#[test]
fn a_typed_colour_is_written_into_the_program_and_a_delete_of_a_joined_part_is_refused() {
    let (mut app, mut bridge) = setup();
    bridge.execute(&mut app, apply(TABLE, true), false).unwrap();
    let leg = names(&app)["table/leg-back-left"];
    let selector = AssistantCadEntitySelector::Occurrences {
        occurrence_ids: vec![leg],
    };
    let edit = |operation| Request::ApplyAndVerify {
        expected: None,
        selection: None,
        program: AssistantCadEditProgram {
            operations: vec![operation],
        },
        validators: Vec::new(),
        timeout_ms: 60_000,
        save: None,
        strict: true,
    };
    let painted = bridge
        .execute(
            &mut app,
            edit(AssistantCadEditOperation::SetColor {
                selector: selector.clone(),
                color: Some([200, 40, 40]),
            }),
            false,
        )
        .unwrap();
    assert_eq!(painted["program_detached"], false, "{painted}");
    let source = app.document.current_rule_program().unwrap().source.clone();
    let call = source
        .lines()
        .find(|line| line.contains("\"table/leg-back-left\""))
        .unwrap();
    assert!(call.ends_with("color=(200, 40, 40)),"), "{call}");
    let snapshot = app.document.current();
    assert_eq!(
        snapshot.occurrence(OccurrenceId(leg)).unwrap().color(),
        Some([200, 40, 40])
    );

    let before = app.live_bridge_stamp();
    let refused = bridge
        .execute(
            &mut app,
            edit(AssistantCadEditOperation::Delete {
                selector,
                dependency_policy:
                    ketchup_assistant::sidecar::AssistantCadDeletePolicy::RemoveReferences,
            }),
            false,
        )
        .unwrap_err();
    // Review 2026-10-19 WB-5: the refusal was always planning_rejected with
    // a bare reason; it keeps its code, the program line and its fix.
    assert_eq!(refused, "program_part_shared_line");
    let details = crate::live_bridge::take_error_details().unwrap();
    assert_eq!(details["code"], "program_part_shared_line");
    assert_eq!(details["target"], "program line 13", "{details}");
    assert!(
        details["reason"]
            .as_str()
            .unwrap()
            .contains("is made on line 13 together with other values"),
        "{details}"
    );
    assert_eq!(
        details["fix_hint"],
        "Put the part's call on a line of its own in the program."
    );
    assert_eq!(app.live_bridge_stamp(), before);
    assert_eq!(app.document.current_rule_program().unwrap().source, source);
}

#[test]
fn a_typed_edit_says_it_detaches_the_program_and_strict_refuses_it() {
    let (mut app, mut bridge) = setup();
    bridge.execute(&mut app, apply(TABLE, true), false).unwrap();
    let leg = names(&app)["table/leg-back-left"];
    let paint_leg = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::SetGrounded {
            selector: AssistantCadEntitySelector::Occurrences {
                occurrence_ids: vec![leg],
            },
            grounded: true,
        }],
    };
    let before = app.live_bridge_stamp();
    let strict = Request::ApplyAndVerify {
        expected: None,
        selection: None,
        program: paint_leg.clone(),
        validators: Vec::new(),
        timeout_ms: 60_000,
        save: None,
        strict: true,
    };
    assert_eq!(
        bridge.execute(&mut app, strict, false),
        Err("program_owned_document")
    );
    assert!(
        Response::error(1, "program_owned_document").result.unwrap()["fix_hint"]
            .as_str()
            .unwrap()
            .contains("program action=apply")
    );
    assert_eq!(app.live_bridge_stamp(), before);

    let proposed = bridge
        .execute(
            &mut app,
            Request::Propose {
                expected: None,
                selection: None,
                program: paint_leg,
            },
            false,
        )
        .unwrap();
    assert_eq!(proposed["detaches_program"], true);
    let committed = bridge
        .execute(
            &mut app,
            Request::Commit {
                expected: None,
                proposal_id: proposed["proposal_id"].as_u64().unwrap(),
            },
            false,
        )
        .unwrap();
    assert_eq!(committed["program_detached"], true, "{committed}");
    assert!(
        committed["warning"]
            .as_str()
            .unwrap()
            .contains("edit action=undo")
    );
    let read = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    assert!(read["source"].is_null());
    assert!(read["hint"].as_str().unwrap().contains("undo"));

    let undone = bridge
        .execute(&mut app, Request::Undo { expected: None }, false)
        .unwrap();
    assert_eq!(undone["program_owned"], true, "{undone}");
    assert_eq!(app.document.current_rule_program().unwrap().source, TABLE);
}

/// Review 2026-10-09 (AI-2): a whole program sent again without overrides used
/// to drop the stored ones (e.g. a Push/Pull from the window) without a word.
#[test]
fn a_whole_program_sent_again_keeps_the_stored_overrides_unless_it_gives_its_own() {
    let (mut app, mut bridge) = setup();
    bridge.execute(&mut app, apply(TABLE, true), false).unwrap();
    let with = |overrides: Option<BTreeMap<String, f64>>, source: &str| Request::ApplyProgram {
        source_folder: None,
        expected: None,
        source: source.to_owned(),
        overrides,
        file_name: None,
        replace_document: false,
    };
    let wide = BTreeMap::from([("width".to_owned(), 900.0)]);
    bridge
        .execute(&mut app, with(Some(wide.clone()), TABLE), false)
        .unwrap();
    let stored = |app: &KetchupApp| {
        app.document
            .current_rule_program()
            .unwrap()
            .overrides
            .clone()
    };
    assert_eq!(stored(&app), wide);

    let edited = format!("{TABLE}{APRON}");
    let applied = bridge
        .execute(&mut app, with(None, &edited), false)
        .unwrap();
    assert_eq!(applied["report"]["ok"], true, "{applied}");
    assert_eq!(stored(&app), wide);

    bridge
        .execute(&mut app, with(Some(BTreeMap::new()), &edited), false)
        .unwrap();
    assert!(stored(&app).is_empty());
}

/// #2477: saved variants belong to the program of the file, so a new source
/// for the same file keeps them and another file does not inherit them.
#[test]
fn a_new_source_for_the_same_file_keeps_its_saved_variants() {
    let (mut app, mut bridge) = setup();
    bridge.execute(&mut app, apply(TABLE, true), false).unwrap();
    let mut program = app.document.current_rule_program().unwrap().clone();
    program.variants = BTreeMap::from([(
        "wide".to_owned(),
        BTreeMap::from([("width".to_owned(), 900.0)]),
    )]);
    app.document
        .replace_rule_program_source(program.clone())
        .unwrap();
    let with = |file_name: Option<&str>| Request::ApplyProgram {
        source_folder: None,
        expected: None,
        source: format!("{TABLE}{APRON}"),
        overrides: Some(BTreeMap::new()),
        file_name: file_name.map(str::to_owned),
        replace_document: false,
    };
    bridge.execute(&mut app, with(None), false).unwrap();
    let current = app.document.current_rule_program().unwrap();
    assert_eq!(current.source, format!("{TABLE}{APRON}"));
    assert_eq!(current.variants, program.variants);

    bridge
        .execute(&mut app, with(Some("other.star")), false)
        .unwrap();
    assert!(
        app.document
            .current_rule_program()
            .unwrap()
            .variants
            .is_empty()
    );
}

/// Review 2026-10-09 (AI-3): one long printed line made the answer of a
/// published change too big, so the agent read `response_limit` and sent the
/// change again.
#[test]
fn a_published_change_with_a_huge_log_still_fits_one_response() {
    let (mut app, mut bridge) = setup();
    let source = "box(\"a\", (10, 10, 10))\nprint(\"x\" * 300000)\n";
    let applied = bridge
        .execute(&mut app, apply(source, true), false)
        .unwrap();
    assert_eq!(applied["change"], "created");
    let bytes = serde_json::to_vec(&applied).unwrap().len();
    assert!(bytes < MAX_RESPONSE_FRAME_BYTES / 2, "{bytes}");
    let line = applied["report"]["log"][0].as_str().unwrap();
    assert!(
        line.starts_with("xxx") && line.chars().count() <= 1000,
        "{}",
        line.len()
    );
}

pub(super) fn evaluate_exact(app: &mut KetchupApp) {
    let worker = exact_worker_candidates()
        .into_iter()
        .find(|path| path.is_file())
        .expect("build ketchup-exact-worker alongside the app tests");
    app.headless_force_exact_worker_path(&worker);
    let snapshot = app.document.current();
    let task = ketchup_application::evaluation::start_exact_evaluation(
        snapshot.clone(),
        &app.file.container_data,
        &app.exact.results,
        &app.exact.topology_results,
        Some(worker),
        || {},
    );
    let products = task.wait(Duration::from_secs(60)).unwrap();
    let report = ketchup_application::evaluation::publish_exact_products(
        &mut app.document,
        &mut app.exact.results,
        &mut app.exact.topology_results,
        &task,
        products,
    )
    .unwrap();
    assert!(report.complete && report.topology_complete, "{report:?}");
    app.exact.source = Some(ketchup_application::evaluation::exact_source(&snapshot));
}

/// Picks every face or edge of the part `name` in turn and returns what the
/// AI reads about each pick.
fn picks(
    app: &mut KetchupApp,
    bridge: &mut LiveBridge,
    name: &str,
    kind: TopologicalElementKind,
) -> Vec<Value> {
    let snapshot = app.document.current();
    let scene = snapshot.scene_query();
    let occurrence = scene
        .iter()
        .find(|part| {
            program_pick::part_name(&snapshot, &part.instance_path).as_deref() == Some(name)
        })
        .unwrap();
    let package = app
        .exact
        .topology_results
        .get_render(&snapshot, occurrence.definition_id)
        .unwrap();
    let producer_feature_id = package.producer_feature_id();
    let count = package
        .topological_references()
        .iter()
        .filter(|reference| reference.kind == kind)
        .count() as u32;
    (0..count)
        .map(|ordinal| {
            assert!(app.select_topological_locator(
                ketchup_interaction::exact_projection::TopologicalPickLocator {
                    instance_path: occurrence.instance_path.clone(),
                    producer_feature_id,
                    kind,
                    ordinal,
                }
            ));
            let status = bridge.execute(app, Request::Status {}, false).unwrap();
            status["selected_context"]["program"].clone()
        })
        .collect()
}

#[test]
fn nested_component_picks_use_instance_names_and_world_frames() {
    let (mut app, mut bridge) = setup();
    let source = "a=box(\"a\", (20,30,40), at=(10,20,0))\ng=group(\"inner\",[a])\nc=component(\"assembly\",[g])\ninstance(\"second\",c,at=(200,300,0),x=(0,1,0))";
    bridge
        .execute(&mut app, apply(source, true), false)
        .unwrap();
    evaluate_exact(&mut app);
    let original = picks(&mut app, &mut bridge, "a", TopologicalElementKind::Face);
    let copied = picks(
        &mut app,
        &mut bridge,
        "second/a",
        TopologicalElementKind::Face,
    );
    assert_eq!(original.len(), 6);
    assert_eq!(copied.len(), 6);
    for face in &copied {
        assert_eq!(face["part"], "second/a");
        assert!(face["face"].is_string(), "{face}");
    }
    let original_x = original.iter().find(|face| face["face"] == "x+").unwrap();
    assert_eq!(original_x["point_world_mm"][0], 30.0);
    let copied_x = copied.iter().find(|face| face["face"] == "x+").unwrap();
    assert_eq!(copied_x["normal_world"], json!([0.0, 1.0, 0.0]));
    assert_eq!(copied_x["point_world_mm"][1], 330.0);
    let edges = picks(
        &mut app,
        &mut bridge,
        "second/a",
        TopologicalElementKind::Edge,
    );
    assert_eq!(edges.len(), 12);
    assert!(edges.iter().all(|edge| {
        edge["part"] == "second/a"
            && edge["edge"]
                .as_array()
                .is_some_and(|faces| faces.len() == 2)
    }));
    let path = app.selected_instance_paths().first().unwrap().clone();
    assert_eq!(
        program_pick::part_name(&app.document.current(), &path).as_deref(),
        Some("second/a")
    );
    let read = bridge
        .execute(&mut app, Request::Program { expected: None }, false)
        .unwrap();
    let part = read["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|part| part["name"] == "second/a")
        .unwrap();
    assert_eq!(part["instance_path"], json!(path));
    assert_eq!(part["lines"], json!([[1, 1], [4, 4]]));
}
#[test]
fn a_picked_face_or_edge_of_a_rotated_part_reads_in_program_terms() {
    const PARTS: &str = "rail = box(\"rail\", (400, 40, 20), at = (100, 200, 0))\n\
        rotate(rail, axis = (0, 1, 0), angle = -90)\n\
        top = extrude(\"top\", profile = [[\"front\", [0, 0], [100, 0]], [\"right\", [100, 0], [100, 50]], \
        [\"back\", [100, 50], [0, 50]], [\"left\", [0, 50], [0, 0]]], distance = 18, at = (600, 0, 0))\n";
    let (mut app, mut bridge) = setup();
    bridge.execute(&mut app, apply(PARTS, true), false).unwrap();
    evaluate_exact(&mut app);

    // Every face of the rotated box is named by its outward normal in the
    // box's own frame, whatever way it faces in the world.
    let faces = picks(&mut app, &mut bridge, "rail", TopologicalElementKind::Face);
    assert_eq!(faces.len(), 6);
    for face in &faces {
        assert_eq!(face["part"], "rail", "{face}");
        let normal = face["normal_local"].as_array().unwrap();
        let axis = (0..3)
            .find(|i| normal[*i].as_f64().unwrap().abs() > 0.999)
            .unwrap();
        let sign = if normal[axis].as_f64().unwrap() > 0.0 {
            "+"
        } else {
            "-"
        };
        let name = format!("{}{sign}", ["x", "y", "z"][axis]);
        assert_eq!(face["face"], name, "{face}");
        assert_eq!(face["on_face"], name, "{face}");
    }
    let up = faces
        .iter()
        .find(|face| face["normal_world"] == json!([0.0, 0.0, 1.0]))
        .expect("the rail has an upward face");
    assert_ne!(up["face"], "z+", "the rail is stood on its end: {up}");
    let up = up["on_face"].as_str().unwrap().to_owned();

    // A profile part's faces carry the program's segment and cap names; an
    // edge is the pair of faces fillet() takes.
    let faces = picks(&mut app, &mut bridge, "top", TopologicalElementKind::Face);
    let mut names = faces
        .iter()
        .map(|face| face["face"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(names, ["back", "end", "front", "left", "right", "start"]);
    let front = faces.iter().find(|face| face["face"] == "front").unwrap();
    assert_eq!(front["normal_world"], json!([0.0, -1.0, 0.0]), "{front}");
    assert_eq!(front["point_world_mm"][1], 0.0, "{front}");
    let edges = picks(&mut app, &mut bridge, "top", TopologicalElementKind::Edge);
    assert_eq!(edges.len(), 12);
    let edge = edges
        .iter()
        .map(|edge| edge["edge"].clone())
        .find(|edge| {
            let mut pair = serde_json::from_value::<Vec<String>>(edge.clone()).unwrap();
            pair.sort();
            pair == ["end", "front"]
        })
        .expect("the top has a front upper edge");

    // What was read goes straight back into the program.
    let used = format!(
        "{PARTS}c = box(\"c\", (20, 20, 20))\non(c, rail, face = \"{up}\")\n\
         fillet(top, edges = [{edge}], radius = 3)\n"
    );
    let (evaluated, report) = ketchup_program::run("table.star", &used, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}\n{used}"));
    assert!(report.ok, "{:#?}", report.issues);
    assert_eq!(evaluated.model.part("top").unwrap().finishes().count(), 1);
    let (c, rail) = (
        evaluated.model.part("c").unwrap(),
        evaluated.model.part("rail").unwrap(),
    );
    assert_eq!(
        c.world_bounds().0[2],
        rail.world_bounds().1[2],
        "c rests on the rail"
    );
}

fn face_count(app: &KetchupApp, name: &str) -> usize {
    let snapshot = app.document.current();
    let occurrence = snapshot
        .occurrences()
        .find(|occurrence| occurrence.name() == name)
        .unwrap();
    app.exact
        .topology_results
        .get_render(&snapshot, occurrence.definition_id())
        .unwrap()
        .topological_references()
        .iter()
        .filter(|reference| reference.kind == TopologicalElementKind::Face)
        .count()
}

#[test]
fn a_fillet_on_a_picked_box_edge_is_written_into_the_program() {
    const BLOCK: &str =
        "block = box(\"block\", (100, 60, 40))\nrotate(block, axis = (0, 0, 1), angle = 30)\n";
    let (mut app, mut bridge) = setup();
    bridge.execute(&mut app, apply(BLOCK, true), false).unwrap();
    evaluate_exact(&mut app);
    assert_eq!(face_count(&app, "block"), 6);

    let edges = picks(&mut app, &mut bridge, "block", TopologicalElementKind::Edge);
    let ordinal = edges
        .iter()
        .position(|edge| {
            let mut pair = serde_json::from_value::<Vec<String>>(edge["edge"].clone()).unwrap();
            pair.sort();
            pair == ["x+", "y+"]
        })
        .expect("the block has an x+/y+ edge") as u32;
    let snapshot = app.document.current();
    let occurrence = snapshot.occurrences().next().unwrap();
    let locator = ketchup_interaction::exact_projection::TopologicalPickLocator {
        instance_path: InstancePath::root(occurrence.id()),
        producer_feature_id: app
            .exact
            .topology_results
            .get_render(&snapshot, occurrence.definition_id())
            .unwrap()
            .producer_feature_id(),
        kind: TopologicalElementKind::Edge,
        ordinal,
    };
    let undo_steps = app.undo_step_count();
    assert!(app.prepare_general_finish(
        locator.clone(),
        ketchup_application::topology::GeneralFinishKind::Fillet,
        5.0
    ));
    assert!(!app.confirm_general_finish());
    assert!(app.wait_for_confirmation(), "{}", app.digest);
    // Naming every picked edge and the fillet's two faces reused the
    // evaluation the apply made; none ran again on the UI thread.
    assert_eq!(app.program_evaluations.on_ui_thread(), 0);

    // The program still owns the part and now says what was done by hand.
    let program = app.document.current_rule_program().unwrap().source.clone();
    assert!(program.starts_with(BLOCK), "{program}");
    let written = program[BLOCK.len()..].trim();
    assert!(
        written == "fillet(\"block\", edges=[[\"x+\", \"y+\"]], radius=5)"
            || written == "fillet(\"block\", edges=[[\"y+\", \"x+\"]], radius=5)",
        "{written}"
    );
    assert_eq!(app.undo_step_count(), undo_steps + 1);
    assert_eq!(names(&app)["block"], occurrence.id().0);
    evaluate_exact(&mut app);
    assert_eq!(face_count(&app, "block"), 7);

    // One Undo returns the sharp box and the source without the fillet.
    bridge
        .execute(&mut app, Request::Undo { expected: None }, false)
        .unwrap();
    assert_eq!(app.document.current_rule_program().unwrap().source, BLOCK);

    // The undone program is evaluated by the next frame on a background
    // thread; picking its edges does not evaluate it on the UI thread.
    let context = egui::Context::default();
    crate::tests::run_frame(&context, egui::RawInput::default(), |context| {
        app.ui(context)
    });
    evaluate_exact(&mut app);
    let edges = picks(&mut app, &mut bridge, "block", TopologicalElementKind::Edge);
    assert!(
        edges.iter().all(|edge| edge["edge"].is_array()),
        "{edges:?}"
    );
    assert_eq!(app.program_evaluations.on_ui_thread(), 0);

    // A Fillet typed while the program is still being evaluated (a house
    // takes a second after Open or Undo) says it is planning instead of
    // freezing the window, and is written once the evaluation arrives.
    let program = app.document.current_rule_program().unwrap().clone();
    let held = app.program_evaluations.hold(&program);
    assert!(app.prepare_general_finish(
        locator,
        ketchup_application::topology::GeneralFinishKind::Fillet,
        5.0
    ));
    assert!(!app.apply_value_input());
    assert_eq!(app.status_key, "status-program-planning");
    assert_eq!(app.document.current_rule_program().unwrap().source, BLOCK);
    crate::tests::run_frame(&context, egui::RawInput::default(), |context| {
        app.ui(context)
    });
    assert_eq!(app.document.current_rule_program().unwrap().source, BLOCK);

    held.send(crate::program_evaluation::ProgramEvaluations::evaluate_for_test(&program))
        .unwrap();
    crate::tests::run_frame(&context, egui::RawInput::default(), |context| {
        app.ui(context)
    });
    app.wait_for_confirmation();
    let program = app.document.current_rule_program().unwrap().source.clone();
    assert!(
        program[BLOCK.len()..]
            .trim()
            .starts_with("fillet(\"block\""),
        "{program}: {}",
        app.digest
    );
    assert_eq!(app.program_evaluations.on_ui_thread(), 0);
}

/// GX-1: a Fillet typed while the program is still evaluated is not written
/// once the evaluation arrives after Esc, nor on an edge picked meanwhile.
#[test]
fn a_value_waiting_for_the_evaluation_is_dropped_by_esc_and_by_another_pick() {
    const BLOCK: &str = "box(\"block\", (100, 60, 40))\n";
    let (mut app, mut bridge) = setup();
    bridge.execute(&mut app, apply(BLOCK, true), false).unwrap();
    evaluate_exact(&mut app);
    // Listing the picks gives the block's edges their topology, picked below.
    assert!(!picks(&mut app, &mut bridge, "block", TopologicalElementKind::Edge).is_empty());
    let snapshot = app.document.current();
    let occurrence = snapshot.occurrences().next().unwrap();
    let edge = |ordinal| ketchup_interaction::exact_projection::TopologicalPickLocator {
        instance_path: InstancePath::root(occurrence.id()),
        producer_feature_id: app
            .exact
            .topology_results
            .get_render(&snapshot, occurrence.definition_id())
            .unwrap()
            .producer_feature_id(),
        kind: TopologicalElementKind::Edge,
        ordinal,
    };
    let (first, second) = (edge(0), edge(1));
    let program = app.document.current_rule_program().unwrap().clone();
    let context = egui::Context::default();
    let fillet = ketchup_application::topology::GeneralFinishKind::Fillet;
    let source = |app: &KetchupApp| app.document.current_rule_program().unwrap().source.clone();

    // Fillet 5, Esc while it waits: "Cancelled" means nothing is written.
    let held = app.program_evaluations.hold(&program);
    assert!(app.prepare_general_finish(first.clone(), fillet, 5.0));
    assert!(!app.apply_value_input());
    assert_eq!(app.status_key, "status-program-planning");
    app.cancel_or_deselect(false);
    assert_eq!(app.digest, app.catalog.text("digest-cancelled"));
    held.send(crate::program_evaluation::ProgramEvaluations::evaluate_for_test(&program))
        .unwrap();
    for _ in 0..2 {
        crate::tests::run_frame(&context, egui::RawInput::default(), |context| {
            app.ui(context)
        });
    }
    assert_eq!(source(&app), BLOCK, "{}", app.digest);

    // Fillet 5 on one edge, then another edge picked while it waits: the
    // value was typed for the first edge and is not put on the second.
    let held = app.program_evaluations.hold(&program);
    assert!(app.prepare_general_finish(first, fillet, 5.0));
    assert!(!app.apply_value_input());
    assert!(app.prepare_general_finish(second, fillet, 5.0));
    held.send(crate::program_evaluation::ProgramEvaluations::evaluate_for_test(&program))
        .unwrap();
    for _ in 0..2 {
        crate::tests::run_frame(&context, egui::RawInput::default(), |context| {
            app.ui(context)
        });
    }
    assert_eq!(source(&app), BLOCK, "{}", app.digest);
}

#[test]
fn a_fillet_on_a_program_that_no_longer_evaluates_says_why() {
    let (mut app, mut bridge) = setup();
    bridge
        .execute(
            &mut app,
            apply("box(\"block\", (100, 60, 40))\n", true),
            false,
        )
        .unwrap();
    // The source no longer evaluates; the parts it made are still there.
    let mut broken = app.document.current_rule_program().unwrap().clone();
    broken.source.push_str("fail(\"the wall is gone\")\n");
    app.document
        .replace_rule_program_source(broken.clone())
        .unwrap();
    evaluate_exact(&mut app);
    let snapshot = app.document.current();
    let occurrence = snapshot.occurrences().next().unwrap();
    let locator = ketchup_interaction::exact_projection::TopologicalPickLocator {
        instance_path: InstancePath::root(occurrence.id()),
        producer_feature_id: app
            .exact
            .topology_results
            .get_render(&snapshot, occurrence.definition_id())
            .unwrap()
            .producer_feature_id(),
        kind: TopologicalElementKind::Edge,
        ordinal: 0,
    };
    assert!(app.prepare_general_finish(
        locator,
        ketchup_application::topology::GeneralFinishKind::Fillet,
        5.0
    ));
    let digest = app.canonical_digest();

    assert!(!app.confirm_general_finish());
    assert!(app.digest.contains("the wall is gone"), "{}", app.digest);
    assert_eq!(app.canonical_digest(), digest);
    assert_eq!(app.document.current_rule_program(), Some(&broken));
}

#[test]
fn applied_program_answers_box_overlaps_with_the_exact_solids() {
    const TRIANGLE: &str =
        "t = extrude(\"t\", profile = [(0, 0), (100, 0), (0, 100)], distance = 20)\n";
    let mut wire = Wire::new();
    // Machined parts require native verification even without boolean cuts.
    let boards = wire
        .call_within(apply(TABLE, true), Duration::from_secs(60))
        .result
        .unwrap();
    let (exact, _) = exact_assemblies::settled_exact_check(&mut wire, &boards);
    assert_eq!(
        (exact["state"].as_str(), exact["collisions"].as_u64()),
        (Some("verified"), Some(0)),
        "{boards}"
    );

    // The cube sits in the corner the triangle leaves empty.
    let corner = format!("{TRIANGLE}c = box(\"c\", (20, 20, 20), at = (70, 70, 0))\n");
    let cleared = wire
        .call_within(apply(&corner, true), Duration::from_secs(60))
        .result
        .unwrap();
    let (exact, issues) = exact_assemblies::settled_exact_check(&mut wire, &cleared);
    assert_eq!(exact["cleared"], 1, "{cleared}");
    assert!(issues.is_empty(), "{issues:#?}");
    // The relation map follows the exact solids: the cube's corner (70, 70)
    // is (140 - 100) / sqrt(2) mm from the hypotenuse.
    let relations = settled_relations(&mut wire);
    assert_eq!(relations[0]["kind"], "gap", "{relations:#?}");
    assert_eq!(relations[0]["gap_mm"], 28.3, "{relations:#?}");

    // Moved onto the triangle's solid part, the same cube collides.
    let solid = format!("{TRIANGLE}c = box(\"c\", (20, 20, 20), at = (10, 10, 0))\n");
    let collides = wire
        .call_within(apply(&solid, false), Duration::from_secs(60))
        .result
        .unwrap();
    let (exact, issues) = exact_assemblies::settled_exact_check(&mut wire, &collides);
    assert_eq!(exact["collisions"], 1, "{collides}");
    assert_eq!(issues[0]["kind"], "collision", "{issues:#?}");
    let relations = settled_relations(&mut wire);
    assert_eq!(relations[0]["status"], "collision", "{relations:#?}");
}

/// The first page of relations of the current program, after its exact check.
fn settled_relations(wire: &mut Wire) -> Vec<Value> {
    let expected = wire.app.live_bridge_stamp();
    let response = wire.answer_within(
        Request::ProgramReport {
            expected,
            section: ReportSection::Relations,
            offset: 0,
            limit: 50,
        },
        Duration::from_secs(60),
    );
    assert!(response.ok, "{response:?}");
    response.result.unwrap()["rows"].as_array().unwrap().clone()
}

/// World origin and axes of the program part `name`.
fn part_frame(app: &KetchupApp, name: &str) -> ([f64; 3], [[f64; 3]; 3]) {
    let program = app.document.current_rule_program().unwrap().clone();
    let model = ketchup_application::plan_rule_program(&app.document, &program)
        .expect("the program plans")
        .evaluated
        .model;
    let part = model.parts.iter().find(|part| part.name == name).unwrap();
    (
        part.at_mm,
        [0, 1, 2].map(|axis| ketchup_program::frame::axis(&part.rotation, axis)),
    )
}

fn local_to_world(origin: [f64; 3], axes: &[[f64; 3]; 3], local: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| origin[i] + (0..3).map(|axis| axes[axis][i] * local[axis]).sum::<f64>())
}

/// Draws a closed shape in the plane through `origin` spanned by `x` and `y`
/// and leaves it selected, as the drawing tools do.
fn draw(
    app: &mut KetchupApp,
    origin: [f64; 3],
    x: [f64; 3],
    y: [f64; 3],
    segments: Vec<ProfileSegment>,
) -> SelectionId {
    let n = ketchup_geometry::linalg::cross(x, y);
    let transform = Transform::from_matrix([
        x[0], y[0], n[0], origin[0], x[1], y[1], n[1], origin[1], x[2], y[2], n[2], origin[2], 0.0,
        0.0, 0.0, 1.0,
    ])
    .unwrap();
    assert!(app.create_segment_profile_at(
        transform,
        segments,
        true,
        "model-default-box",
        "model-default-profile"
    ));
    app.selection.primary.clone().unwrap()
}

fn lines(points: &[[f64; 2]]) -> Vec<ProfileSegment> {
    (0..points.len())
        .map(|index| ProfileSegment::Line {
            start_mm: points[index],
            end_mm: points[(index + 1) % points.len()],
        })
        .collect()
}

/// Push/Pull of the selected drawn shape by `distance`, confirmed with Enter.
fn push_pull_drawn(app: &mut KetchupApp, distance: &str) -> bool {
    app.set_push_pull_distance_input(distance);
    assert!(app.start_preview(), "{}", app.digest);
    assert!(app.has_drawn_shape_preview(), "{}", app.digest);
    app.confirm_preview()
}

pub(super) fn exact_volume(app: &KetchupApp, name: &str) -> f64 {
    let snapshot = app.document.current();
    let occurrence = snapshot
        .occurrences()
        .find(|occurrence| occurrence.name() == name)
        .unwrap();
    let package = app
        .exact
        .topology_results
        .get_render(&snapshot, occurrence.definition_id())
        .unwrap();
    let ketchup_model::exact_product::ExactBodyPackage::Graph(graph) = package.as_ref() else {
        panic!("{name}: an exact graph is required")
    };
    assert_eq!(graph.topology_counts[3..], [1, 1], "{name}");
    graph.volume_mm3
}

fn assert_volume(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1.0e-3 * expected.abs().max(1.0),
        "{actual} != {expected}"
    );
}

const BLOCK_VOLUME: f64 = 100.0 * 60.0 * 40.0;

#[test]
fn a_shape_drawn_on_a_side_of_a_rotated_program_part_is_pushed_in_as_a_pocket() {
    const BLOCK: &str =
        "block = box(\"block\", (100, 60, 40))\nrotate(block, axis = (0, 0, 1), angle = 30)\n";
    let (mut app, mut bridge) = setup();
    bridge.execute(&mut app, apply(BLOCK, true), false).unwrap();
    let (origin, axes) = part_frame(&app, "block");
    // On the y- face (u along x, v along z), drawn looking out of it.
    draw(
        &mut app,
        local_to_world(origin, &axes, [0.0; 3]),
        axes[0],
        axes[2],
        lines(&[[20.0, 10.0], [50.0, 10.0], [50.0, 30.0], [20.0, 30.0]]),
    );
    let drawn = names(&app);
    assert_eq!(drawn.len(), 2);
    let undo_steps = app.undo_step_count();

    assert!(push_pull_drawn(&mut app, "-8"), "{}", app.digest);
    let program = app.document.current_rule_program().unwrap().source.clone();
    assert_eq!(
        &program[BLOCK.len()..],
        "pocket_shape(\"block\", \"y-\", [[20, 10], [50, 10], [50, 30], [20, 30]], 8, name=\"pocket 1\")\n"
    );
    assert_eq!(app.undo_step_count(), undo_steps + 1);
    // The drawn shape is used up and the part keeps its identity.
    assert_eq!(
        names(&app),
        BTreeMap::from([("block".to_owned(), drawn["block"])])
    );
    evaluate_exact(&mut app);
    assert_volume(
        exact_volume(&app, "block"),
        BLOCK_VOLUME - 30.0 * 20.0 * 8.0,
    );

    bridge
        .execute(&mut app, Request::Undo { expected: None }, false)
        .unwrap();
    assert_eq!(app.document.current_rule_program().unwrap().source, BLOCK);
    assert_eq!(names(&app), drawn);
}

#[test]
fn a_shape_drawn_facing_into_a_part_keeps_its_arc_and_pulls_out_a_boss() {
    const BLOCK: &str = "block = box(\"block\", (100, 60, 40))\n";
    let (mut app, mut bridge) = setup();
    bridge.execute(&mut app, apply(BLOCK, true), false).unwrap();
    // On the x+ face (u = y, v = z) with the drawing's normal pointing into
    // the part: drawn (a, b) is (u, v) = (a, 40 - b), so the loop is mirrored.
    // A quarter disc: the arc must stay the short way round in (u, v).
    draw(
        &mut app,
        [100.0, 0.0, 40.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, -1.0],
        vec![
            ProfileSegment::Line {
                start_mm: [30.0, 20.0],
                end_mm: [40.0, 20.0],
            },
            ProfileSegment::CircularArc {
                start_mm: [40.0, 20.0],
                end_mm: [30.0, 10.0],
                center_mm: [30.0, 20.0],
                clockwise: true,
            },
            ProfileSegment::Line {
                start_mm: [30.0, 10.0],
                end_mm: [30.0, 20.0],
            },
        ],
    );
    // Against the drawing's normal is out of the part.
    assert!(push_pull_drawn(&mut app, "-10"), "{}", app.digest);
    let program = app.document.current_rule_program().unwrap().source.clone();
    assert_eq!(
        &program[BLOCK.len()..],
        "boss(\"block\", \"x+\", [[\"edge1\", [30, 20], [40, 20]], [\"edge2\", [40, 20], [30, 30], {\"center\": (30, 20), \"clockwise\": False}], [\"edge3\", [30, 30], [30, 20]]], 10, name=\"boss 1\")\n"
    );
    assert_eq!(names(&app).len(), 1);
    evaluate_exact(&mut app);
    assert_volume(
        exact_volume(&app, "block"),
        BLOCK_VOLUME + std::f64::consts::PI * 100.0 / 4.0 * 10.0,
    );
}

#[test]
fn only_shapes_lying_on_a_part_face_become_program_edits_and_may_run_off_it() {
    const BLOCK: &str = "block = box(\"block\", (100, 60, 40))\n";
    let (mut app, mut bridge) = setup();
    bridge.execute(&mut app, apply(BLOCK, true), false).unwrap();
    let square = lines(&[[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]]);

    // Floating above the part, tilted against its top, or next to it on the
    // top's plane: none of these is on a face, so each would become a part of
    // its own, not a pocket or a boss.
    let tilt = 0.5f64.sqrt();
    for (origin, y) in [
        ([0.0, 0.0, 100.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, 40.0], [0.0, tilt, tilt]),
        ([150.0, 0.0, 40.0], [0.0, 1.0, 0.0]),
    ] {
        let shape = draw(&mut app, origin, [1.0, 0.0, 0.0], y, square.clone());
        assert!(
            matches!(
                app.drawn_shape_edit(&shape, -5.0),
                Some(Ok(edit)) if edit.kind == crate::drawn_shape::DrawnShapeKind::Part
            ),
            "{origin:?} {y:?}"
        );
    }
    let program = app.document.current_rule_program().unwrap().source.clone();
    assert_eq!(program, BLOCK);

    // A preview is not confirmed once the distance changed under it.
    let shape = draw(
        &mut app,
        [0.0, 0.0, 40.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        lines(&[[80.0, 20.0], [130.0, 20.0], [130.0, 40.0], [80.0, 40.0]]),
    );
    app.set_push_pull_distance_input("-5");
    assert!(app.start_preview(), "{}", app.digest);
    app.set_push_pull_distance_input("-6");
    assert!(!app.confirm_preview());
    assert_eq!(app.document.current_rule_program().unwrap().source, BLOCK);

    // Running off the end of the top face mills only what lies on the part.
    assert_eq!(app.selection.primary.as_ref(), Some(&shape));
    assert!(push_pull_drawn(&mut app, "-5"), "{}", app.digest);
    let program = app.document.current_rule_program().unwrap().source.clone();
    assert_eq!(
        &program[BLOCK.len()..],
        "pocket_shape(\"block\", \"z+\", [[80, 20], [130, 20], [130, 40], [80, 40]], 5, name=\"pocket 1\")\n"
    );
    evaluate_exact(&mut app);
    assert_volume(
        exact_volume(&app, "block"),
        BLOCK_VOLUME - 20.0 * 20.0 * 5.0,
    );
}

#[test]
fn a_rectangle_or_an_ellipse_drawn_beside_program_parts_becomes_a_program_part() {
    const BLOCK: &str = "block = box(\"block\", (100, 60, 40))\n";
    let (mut app, mut bridge) = setup();
    bridge.execute(&mut app, apply(BLOCK, true), false).unwrap();
    // Far from the origin, as beside a house.
    draw(
        &mut app,
        [-2500.0, -2500.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        lines(&[[0.0, 0.0], [1000.0, 0.0], [1000.0, 700.0], [0.0, 700.0]]),
    );
    assert!(push_pull_drawn(&mut app, "420"), "{}", app.digest);
    draw(
        &mut app,
        [-2500.0, 2500.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        ketchup_model::document::ellipse_segments([0.0, 0.0], 1220.0, 820.0, 0.6),
    );
    assert!(push_pull_drawn(&mut app, "300"), "{}", app.digest);

    let program = app.document.current_rule_program().unwrap().source.clone();
    assert!(program.starts_with(BLOCK), "{program}");
    assert!(program.contains("place(extrude(\"shape 1\""), "{program}");
    assert!(program.contains("place(extrude(\"shape 2\""), "{program}");
    // The drawn shapes are used up.
    assert_eq!(names(&app).len(), 3, "{:?}", names(&app));
    evaluate_exact(&mut app);
    assert_volume(exact_volume(&app, "shape 1"), 1000.0 * 700.0 * 420.0);
    assert_volume(
        exact_volume(&app, "shape 2"),
        std::f64::consts::PI * 1220.0 * 820.0 * 300.0,
    );
}

/// Bug report 2026-10-22 (#2586): a program that replaced the saved document
/// of a window left the window without its file, so Save answered
/// save_path_required and Save As back to that file was refused.
#[test]
fn a_program_that_replaces_a_saved_document_saves_back_to_its_file() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("kotvenie_35x35.ketchup");
    let dialogs = ScriptedFileDialogs::new();
    let probe = dialogs.clone();
    let mut app = KetchupApp::new().with_dialogs(Box::new(dialogs));
    app.selection.clear();
    assert!(app.create_box());
    assert!(app.save_document_to(&path));
    let mut bridge = transport::start(egui::Context::default()).unwrap();
    let source = "box(\"kotva\", (35, 35, 200))\n";
    let replaced = names(&app);

    bridge
        .execute(&mut app, apply(source, true), false)
        .unwrap();
    assert_eq!(app.document_path(), Some(path.as_path()), "{}", app.digest);
    assert!(app.is_dirty());
    // A zero-byte lock file left from earlier saves is no lock: the OS lock on it is.
    let leftover_lock = path.with_extension("ketchup.save-lock");
    std::fs::write(&leftover_lock, b"").unwrap();
    let saved = bridge
        .execute(&mut app, Request::Save { expected: None }, false)
        .unwrap();
    assert_eq!(saved["saved"], true, "{saved}");
    let saved_as = bridge
        .execute(
            &mut app,
            Request::SaveAs {
                expected: None,
                path: path.to_string_lossy().into_owned(),
            },
            false,
        )
        .unwrap();
    assert_eq!(saved_as["saved"], true, "{saved_as}");
    assert!(probe.high_risk_prompts().is_empty());

    let mut reopened = KetchupApp::new();
    assert!(reopened.open_document_path(&path));
    assert_eq!(
        reopened.document.current_rule_program().unwrap().source,
        source
    );

    // Review 2026-10-24 UI-22: the replacement is one Undo step on the same document,
    // so Undo brings back the model it replaced, not an empty one.
    assert!(app.undo(), "{}", app.digest);
    assert_eq!(names(&app), replaced, "{}", app.digest);
    assert_eq!(app.document_path(), Some(path.as_path()));
}

/// Bug report 2026-10-22 (#2586): a refused save answered save_rejected with
/// no reason, though the window had one.
#[test]
fn a_refused_save_tells_the_client_why() {
    let directory = tempfile::tempdir().unwrap();
    // A folder named as a document (review 2026-11-08 SEC-240).
    let folder = directory.path().join("plan.ketchup");
    std::fs::create_dir(&folder).unwrap();
    let (mut app, mut bridge) = setup();
    take_error_details();
    assert_eq!(
        bridge.execute(
            &mut app,
            Request::SaveAs {
                expected: None,
                path: folder.to_string_lossy().into_owned(),
            },
            false,
        ),
        Err("save_rejected")
    );
    let rejection = take_error_details().expect("the refusal is recorded");
    assert_eq!(rejection["code"], "save_rejected", "{rejection}");
    let reason = rejection["reason"].as_str().unwrap_or_default();
    assert!(
        reason.contains("the target path is a directory"),
        "{rejection}"
    );
}
