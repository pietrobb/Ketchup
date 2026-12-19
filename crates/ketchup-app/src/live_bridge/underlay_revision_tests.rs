//! `file action=import as_underlay=true revision_of=N` (review 2026-11-08 §5.3): the
//! architect's revision B of the plan traced as underlay N is compared with it entity by
//! entity, by handle, and what changed, was added or removed lies on N as an underlay of
//! its own, on three layers, as one Undo step, wherever N was placed.

use super::underlay_objects::{ask, imported};
use super::*;

/// A national-grid easting: the plan lies far from the origin, as a surveyed one does.
const EAST_MM: f64 = 500_000_000.0;

fn line(handle: &str, from: [f64; 2], to: [f64; 2]) -> String {
    format!(
        "0\nLINE\n5\n{handle}\n100\nAcDbEntity\n8\nwalls\n100\nAcDbLine\n\
         10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n",
        from[0] + EAST_MM,
        from[1],
        to[0] + EAST_MM,
        to[1]
    )
}

fn drawing(entities: &[String]) -> String {
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{}0\nENDSEC\n0\nEOF\n",
        entities.concat()
    )
}

/// Revision A: a room 6 × 4 m.
fn revision_a() -> String {
    drawing(&[
        line("A0", [0.0, 0.0], [6000.0, 0.0]),
        line("A1", [6000.0, 0.0], [6000.0, 4000.0]),
        line("A2", [6000.0, 4000.0], [0.0, 4000.0]),
        line("A3", [0.0, 4000.0], [0.0, 0.0]),
    ])
}

/// Revision B: the east wall moved 300 mm out, the north wall with it, a partition added
/// and the west wall taken out.
fn revision_b() -> String {
    drawing(&[
        line("A0", [0.0, 0.0], [6000.0, 0.0]),
        line("A1", [6300.0, 0.0], [6300.0, 4000.0]),
        line("A2", [6300.0, 4000.0], [0.0, 4000.0]),
        line("B0", [3000.0, 0.0], [3000.0, 4000.0]),
    ])
}

fn call(app: &mut KetchupApp, bridge: &mut LiveBridge, method: &str, arguments: Value) -> Value {
    let mut arguments = arguments;
    arguments["expected"] = serde_json::to_value(app.live_bridge_stamp()).unwrap();
    bridge
        .execute(app, ask(method, arguments), false)
        .unwrap_or_else(|code| panic!("{method}: {code}: {:?}", take_error_details()))
}

fn import_revision(
    app: &mut KetchupApp,
    bridge: &mut LiveBridge,
    source: &str,
    arguments: Value,
) -> Result<Value, &'static str> {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plan-rev-b.dxf");
    std::fs::write(&path, source).unwrap();
    let mut arguments = arguments;
    arguments["path"] = json!(path.display().to_string());
    arguments["expected"] = serde_json::to_value(app.live_bridge_stamp()).unwrap();
    bridge.execute(app, ask("import", arguments), false)
}

/// Where the point `local_mm` of underlay `id`'s drawing lies in the document.
fn in_document(app: &KetchupApp, id: u64, local_mm: [f64; 2]) -> [f64; 2] {
    let snapshot = app.document.current();
    let underlay = snapshot
        .underlay(ketchup_model::underlay::UnderlayId(id))
        .unwrap();
    let [x, y, _] = underlay
        .placement
        .transform_point([local_mm[0], local_mm[1], 0.0]);
    [x, y]
}

#[test]
fn the_architects_revision_lies_on_the_traced_plan_as_its_changes() {
    let (mut app, mut bridge, offset) = imported(&revision_a());
    // The plan was placed on the model: its south-west corner at the origin.
    let at = |[x, y]: [f64; 2]| [x + EAST_MM - offset[0], y - offset[1]];
    call(
        &mut app,
        &mut bridge,
        "fit_underlay",
        json!({"underlay_id": 1, "from_mm": [at([0.0, 0.0]), at([6000.0, 0.0])], "to_mm": [[0.0, 0.0], [6000.0, 0.0]], "scale": false}),
    );
    let steps = app.undo_step_count();
    let answer = import_revision(
        &mut app,
        &mut bridge,
        &revision_b(),
        json!({"as_underlay": true, "revision_of": 1}),
    )
    .unwrap_or_else(|code| panic!("{code}: {:?}", take_error_details()));
    let comparison = &answer["comparison"];
    let handles = |kind: &str| {
        comparison[kind]
            .as_array()
            .unwrap()
            .iter()
            .map(|entity| entity["handle"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(handles("changed"), ["A1", "A2"], "{answer}");
    assert_eq!(handles("added"), ["B0"]);
    assert_eq!(handles("removed"), ["A3"]);
    assert_eq!(comparison["counts"]["unchanged"], 1);
    assert_eq!(comparison["counts"]["changed"], 2);
    assert_eq!(comparison["listed_all"], true);
    assert_eq!(answer["overlay_layers"]["added"], "Added");
    assert_eq!(answer["overlay_underlay_id"], 2);
    assert_eq!(app.undo_step_count(), steps + 1, "one Undo step");

    let snapshot = app.document.current();
    let overlay = snapshot
        .underlay(ketchup_model::underlay::UnderlayId(2))
        .unwrap()
        .clone();
    assert_eq!(overlay.name, "plan · changes in plan-rev-b");
    let layers = overlay
        .layers
        .iter()
        .map(|layer| layer.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(layers, ["Changed", "Added", "Removed"]);
    // The partition, added at x 3000 of the drawing, lies where the plan has x 3000.
    let lines = app.cached_underlay_lines(&overlay).unwrap();
    let added = lines.layers()[1].polylines().collect::<Vec<_>>();
    assert_eq!(added.len(), 1);
    let ends = added[0]
        .iter()
        .map(|&point| in_document(&app, 2, point))
        .collect::<Vec<_>>();
    let on_plan = [[3000.0, 0.0], [3000.0, 4000.0]]
        .map(|[x, y]| in_document(&app, 1, [x + EAST_MM - offset[0], y - offset[1]]));
    for (end, expected) in ends.iter().zip(on_plan) {
        assert!(
            (end[0] - expected[0]).abs() < 0.01 && (end[1] - expected[1]).abs() < 0.01,
            "{end:?} on the plan at {expected:?}"
        );
    }
    assert!(
        (on_plan[0][0] - 3000.0).abs() < 0.01 && on_plan[0][1].abs() < 0.01,
        "the plan was placed with its corner at the origin: {on_plan:?}"
    );
    assert_eq!(
        lines.layers()[2].polylines().count(),
        1,
        "the west wall removed"
    );

    app.dispatch_command(AppCommand::Undo);
    assert_eq!(app.document.current().underlays().count(), 1);
}

#[test]
fn revision_handles_and_overlay_geometry_are_independent_of_entity_order() {
    let wall = |handle: &str, x| line(handle, [x, 0.0], [x, 4000.0]);
    let mut a = [wall("A0", 1000.0), wall("A1", 6000.0), wall("A3", 0.0)];
    let mut b = [wall("A0", 1000.0), wall("A1", 6300.0), wall("B0", 3000.0)];
    let compare = |a: &[String], b: &[String]| {
        let (mut app, mut bridge, _) = imported(&drawing(a));
        let answer = import_revision(
            &mut app,
            &mut bridge,
            &drawing(b),
            json!({"as_underlay": true, "revision_of": 1}),
        )
        .unwrap();
        let comparison = &answer["comparison"];
        assert_eq!(
            comparison["counts"],
            json!({
                "unchanged": 1, "changed": 1, "added": 1, "removed": 1,
                "renumbered": 0, "without_handle": 0,
            })
        );
        let id = answer["overlay_underlay_id"].as_u64().unwrap();
        let snapshot = app.document.current();
        let overlay = snapshot
            .underlay(ketchup_model::underlay::UnderlayId(id))
            .unwrap();
        let lines = app.cached_underlay_lines(overlay).unwrap();
        let objects = lines.objects();
        assert_eq!(
            objects.objects.len(),
            3,
            "unchanged A0 stays off the overlay"
        );
        let [dx, dy] = overlay.offset_mm();
        for (kind, layer, handle, x) in [
            ("changed", "Changed", "A1", 6300.0),
            ("added", "Added", "B0", 3000.0),
            ("removed", "Removed", "A3", 0.0),
        ] {
            assert_eq!(comparison[kind][0]["handle"], handle);
            let object = objects
                .objects
                .iter()
                .find(|o| objects.layer_name(o) == layer)
                .unwrap();
            assert_eq!(format!("{:X}", object.handle), handle);
            let index = overlay.layers.iter().position(|l| l.name == layer).unwrap();
            let runs = lines.layers()[index].polylines().collect::<Vec<_>>();
            assert_eq!(runs.len(), 1);
            assert_eq!(runs[0].len(), 2);
            for (point, y) in runs[0].iter().zip([0.0, 4000.0]) {
                assert!(
                    (point[0] + dx - EAST_MM - x).abs() < 0.01,
                    "{handle}: {point:?}"
                );
                assert!((point[1] + dy - y).abs() < 0.01, "{handle}: {point:?}");
            }
        }
        comparison.clone()
    };
    let expected = compare(&a, &b);
    a.reverse();
    assert_eq!(compare(&a, &b), expected);
    b.rotate_left(1);
    assert_eq!(compare(&a, &b), expected);
    a.reverse();
    assert_eq!(compare(&a, &b), expected);
}

#[test]
fn a_revision_without_changes_adds_nothing_and_a_wrong_request_is_refused() {
    let (mut app, mut bridge, _) = imported(&revision_a());
    let steps = app.undo_step_count();
    let same = import_revision(
        &mut app,
        &mut bridge,
        &revision_a(),
        json!({"as_underlay": true, "revision_of": 1}),
    )
    .unwrap();
    assert_eq!(same["overlay_underlay_id"], Value::Null, "{same}");
    assert_eq!(same["comparison"]["counts"]["unchanged"], 4);
    assert_eq!(app.undo_step_count(), steps);

    let no_underlay = import_revision(
        &mut app,
        &mut bridge,
        &revision_b(),
        json!({"as_underlay": true, "revision_of": 9}),
    );
    assert_eq!(no_underlay, Err("entity_not_found"));
    let as_model = import_revision(
        &mut app,
        &mut bridge,
        &revision_b(),
        json!({"revision_of": 1}),
    );
    assert_eq!(as_model, Err("invalid_params"));
    assert_eq!(app.document.current().underlays().count(), 1);
}

/// Review 2026-11-10 og:R1110-UL-403: the answer carried the whole comparison, megabytes
/// for a renumbered plan. It carries the counts and the first rows of each list; the rest
/// is paged through the overlay's objects on the layer of the list.
#[test]
fn a_large_revision_answers_with_counts_and_a_first_page() {
    let (mut app, mut bridge, _) = imported(&revision_a());
    let extra = crate::live_bridge::dwg_import::REVISION_ROWS + 50;
    let mut entities = (0..extra)
        .map(|at| {
            let x = 100.0 + 10.0 * f64::from(u32::try_from(at).unwrap());
            line(&format!("D{at:X}"), [x, 100.0], [x, 200.0])
        })
        .collect::<Vec<_>>();
    entities.extend((0..4).map(|at| {
        let ends = [[0.0, 0.0], [6000.0, 0.0], [6000.0, 4000.0], [0.0, 4000.0]];
        line(&format!("A{at}"), ends[at], ends[(at + 1) % 4])
    }));
    let answer = import_revision(
        &mut app,
        &mut bridge,
        &drawing(&entities),
        json!({"as_underlay": true, "revision_of": 1}),
    )
    .unwrap_or_else(|code| panic!("{code}: {:?}", take_error_details()));
    let comparison = &answer["comparison"];
    assert_eq!(comparison["counts"]["added"], extra, "{comparison}");
    assert_eq!(comparison["counts"]["unchanged"], 4);
    assert_eq!(
        comparison["added"].as_array().unwrap().len(),
        crate::live_bridge::dwg_import::REVISION_ROWS
    );
    assert_eq!(comparison["listed_all"], false);
    // The rest, through the overlay's objects on the layer of the added.
    let page = call(
        &mut app,
        &mut bridge,
        "underlay_objects",
        json!({"underlay_id": answer["overlay_underlay_id"],
            "layer": answer["overlay_layers"]["added"], "offset": 100, "limit": 100}),
    );
    assert_eq!(page["objects"].as_array().unwrap().len(), 50, "{page}");
}

/// A drawing of DXF `version` whose header names `code_page`: the room of revision A or B
/// and a note, `note` being its bytes in the file.
fn note_drawing(version: &str, code_page: &str, revision: &str, note: &[u8]) -> Vec<u8> {
    // Each revision's note is another entity, of a handle of its own and elsewhere, so it
    // is not paired with the other as renumbered.
    let (walls, note_handle, note_x) = if revision == "a" {
        (revision_a(), "C1", EAST_MM)
    } else {
        (revision_b(), "C2", EAST_MM + 1000.0)
    };
    let entities = walls
        .split_once("ENTITIES\n")
        .and_then(|(_, rest)| rest.split_once("0\nENDSEC\n0\nEOF"))
        .map(|(entities, _)| entities.to_owned())
        .unwrap();
    let mut source = format!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\n{version}\n9\n$DWGCODEPAGE\n3\n{code_page}\n\
         9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}\
         0\nTEXT\n5\n{note_handle}\n8\nnotes\n10\n{note_x}\n20\n0\n40\n200\n1\n"
    )
    .into_bytes();
    source.extend_from_slice(note);
    source.extend_from_slice(b"\n0\nENDSEC\n0\nEOF\n");
    source
}

/// Review 2026-11-10 UL-400: the code page the plan was read in is that of its revision
/// only while the revision is a drawing before DXF 2007. One saved as DXF 2013, UTF-8
/// whatever code page its header names, was refused it, so no revision of a plan read in
/// a chosen code page could be compared once the architect saved it anew.
#[test]
fn a_revision_saved_as_dxf_2013_is_compared_with_a_plan_read_in_a_chosen_code_page() {
    // „Dĺžka steny“ in Windows-1250, under a header naming Windows-1252.
    let central = b"D\xE5\x9Eka steny";
    let directory = tempfile::tempdir().unwrap();
    let plan = directory.path().join("plan.dxf");
    std::fs::write(&plan, note_drawing("AC1015", "ANSI_1252", "a", central)).unwrap();
    let (_, mut bridge) = setup();
    let mut app = KetchupApp::with_catalog_and_initial_box(crate::LocaleCatalog::english(), false);
    app.selection.clear();
    call(
        &mut app,
        &mut bridge,
        "import",
        json!({"path": plan.display().to_string(), "as_underlay": true, "code_page": "ANSI_1250"}),
    );
    let added_note = |app: &KetchupApp, answer: &Value| {
        let id = answer["overlay_underlay_id"].as_u64().unwrap();
        let snapshot = app.document.current();
        let overlay = snapshot
            .underlay(ketchup_model::underlay::UnderlayId(id))
            .unwrap();
        let lines = app.cached_underlay_lines(overlay).unwrap();
        // Changed, Added, Removed: the note added is on the second.
        lines.layers()[1]
            .texts()
            .iter()
            .map(|text| text.text.clone())
            .collect::<Vec<_>>()
    };

    for (version, code_page) in [("AC1027", "ANSI_1252"), ("AC1021", "ANSI_1250")] {
        let source = note_drawing(version, code_page, "b", "Dĺžka steny".as_bytes());
        let path = directory.path().join(format!("plan-{version}.dxf"));
        std::fs::write(&path, source).unwrap();
        let answer = call(
            &mut app,
            &mut bridge,
            "import",
            json!({"path": path.display().to_string(), "as_underlay": true, "revision_of": 1}),
        );
        assert_eq!(
            answer["comparison"]["added"].as_array().unwrap().len(),
            2,
            "{answer}"
        );
        assert_eq!(added_note(&app, &answer), ["Dĺžka steny"], "{version}");
    }
    // A revision before DXF 2007 is still read in the plan's code page, not its header's.
    let path = directory.path().join("plan-AC1015.dxf");
    std::fs::write(&path, note_drawing("AC1015", "ANSI_1252", "b", central)).unwrap();
    let answer = call(
        &mut app,
        &mut bridge,
        "import",
        json!({"path": path.display().to_string(), "as_underlay": true, "revision_of": 1}),
    );
    assert_eq!(added_note(&app, &answer), ["Dĺžka steny"]);
}
