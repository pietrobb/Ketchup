//! `drawing action=rooms` (review 2026-11-08 §5.3): the rooms of an architect's plan get a
//! solid hatch, their name and area, and a table of rooms with the total, written into the
//! drawing as one Undo step and exported as HATCH and TEXT that import again as fills.

use super::underlay_objects::ask;
use super::*;

/// A closed polyline on layer `walls` through `corners`, with handle `handle`.
fn walls(handle: &str, corners: &[[f64; 2]]) -> String {
    let points: String = corners
        .iter()
        .map(|[x, y]| format!("10\n{x}\n20\n{y}\n"))
        .collect();
    format!(
        "0\nLWPOLYLINE\n5\n{handle}\n100\nAcDbEntity\n8\nwalls\n100\nAcDbPolyline\n90\n{}\n70\n1\n{points}",
        corners.len()
    )
}

/// Room A 4 × 3 m with a column 0.5 × 0.5 m in it (11.75 m²) and room B 3 × 2.5 m
/// (7.5 m²), and the label of A on layer `areas`, in a drawing of version `version`.
fn plan(version: Option<&str>) -> String {
    let version = version.map_or(String::new(), |version| {
        format!("9\n$ACADVER\n1\n{version}\n9\n$HANDSEED\n5\nFFFF\n")
    });
    format!(
        "0\nSECTION\n2\nHEADER\n{version}9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
         {}{}{}\
         0\nTEXT\n5\n40\n100\nAcDbEntity\n8\nareas\n100\nAcDbText\n10\n300\n20\n2600\n30\n0\n40\n100\n1\nKitchen\n100\nAcDbText\n\
         0\nENDSEC\n0\nEOF\n",
        walls(
            "10",
            &[[0.0, 0.0], [4000.0, 0.0], [4000.0, 3000.0], [0.0, 3000.0]]
        ),
        walls(
            "20",
            &[
                [1000.0, 1000.0],
                [1500.0, 1000.0],
                [1500.0, 1500.0],
                [1000.0, 1500.0]
            ]
        ),
        walls(
            "30",
            &[
                [5000.0, 0.0],
                [8000.0, 0.0],
                [8000.0, 2500.0],
                [5000.0, 2500.0]
            ]
        ),
    )
}

fn import(path: &std::path::Path) -> Request {
    Request::Import {
        expected: None,
        path: path.display().to_string(),
        unit: None,
        as_underlay: true,
        revision_of: None,
        code_page: None,
    }
}

/// The plan of `version` written into `directory` and imported, and how far the import
/// moved it.
fn imported(
    directory: &std::path::Path,
    version: Option<&str>,
) -> (KetchupApp, LiveBridge, [f64; 2]) {
    let source = directory.join("plan.dxf");
    std::fs::write(&source, plan(version)).unwrap();
    let (_, mut bridge) = setup();
    let mut app = KetchupApp::with_catalog_and_initial_box(crate::LocaleCatalog::english(), false);
    app.selection.clear();
    let answer = bridge.execute(&mut app, import(&source), false).unwrap();
    let offset = serde_json::from_value(answer["underlay"]["offset_mm"].clone()).unwrap();
    (app, bridge, offset)
}

/// The areas of the hatches of underlay `id`, in m², smallest first.
fn hatch_areas(bridge: &mut LiveBridge, app: &mut KetchupApp, id: u64) -> Vec<f64> {
    let found = bridge
        .execute(
            app,
            ask(
                "underlay_objects",
                json!({"underlay_id": id, "object_kind": "HATCH"}),
            ),
            false,
        )
        .unwrap();
    let mut areas = found["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["area_m2"].as_f64().unwrap())
        .collect::<Vec<_>>();
    areas.sort_by(f64::total_cmp);
    areas
}

#[test]
fn a_client_writes_the_areas_of_rooms_into_the_drawing_and_exports_them_as_hatch_and_text() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, mut bridge, offset) = imported(directory.path(), Some("AC1015"));
    let at = |[x, y]: [f64; 2]| [x - offset[0], y - offset[1]];
    let digest = app.canonical_digest();
    let undo = app.undo_step_count();
    let rooms = json!([
        {"at_mm": at([500.0, 2500.0]), "name": "1.01 Kuchyňa"},
        {"at_mm": at([6000.0, 1000.0]), "name": " 1.02 Izba "},
    ]);

    let answer = bridge
        .execute(
            &mut app,
            ask(
                "drawing_rooms",
                json!({"layer": "areas", "rooms": rooms, "language": "sk", "text_height_mm": 100}),
            ),
            false,
        )
        .unwrap();
    assert_eq!(answer["rooms"][0]["area_m2"], 11.75, "{answer}");
    assert_eq!(answer["rooms"][0]["holes"], 1, "the column: {answer}");
    assert_eq!(answer["rooms"][1]["area_m2"], 7.5, "{answer}");
    assert_eq!(answer["rooms"][1]["name"], "1.02 Izba", "{answer}");
    assert_eq!(answer["total_m2"], 19.25, "{answer}");
    assert_eq!(answer["language"], "sk", "{answer}");
    // Per room a hatch and two texts; the table its frame, 3 rules across, 2 down and the
    // texts of its header (3), rooms (2 × 3) and total (2).
    assert_eq!(answer["drawn"], 6 + 6 + 11, "{answer}");
    assert_eq!(answer["table"]["object_ids"].as_array().unwrap().len(), 17);
    assert_eq!(app.undo_step_count(), undo + 1, "one Undo step");
    assert_eq!(hatch_areas(&mut bridge, &mut app, 1), [7.5, 11.75]);
    let texts = bridge
        .execute(
            &mut app,
            ask("underlay_objects", json!({"text": "m²"})),
            false,
        )
        .unwrap();
    let texts = texts.to_string();
    for expected in ["11,75 m²", "7,50 m²", "Plocha [m²]"] {
        assert!(texts.contains(expected), "{expected} in {texts}");
    }
    let total = bridge
        .execute(
            &mut app,
            ask("underlay_objects", json!({"text": "Spolu"})),
            false,
        )
        .unwrap();
    assert_eq!(total["matched"], 1, "{total}");

    // Exported, the drawing carries them as HATCH and TEXT, and imports again with them.
    let output = directory.path().join("areas.dxf");
    bridge
        .execute(
            &mut app,
            ask(
                "drawing_export",
                json!({"path": output.display().to_string()}),
            ),
            false,
        )
        .unwrap();
    let written = std::fs::read_to_string(&output).unwrap();
    let source = std::fs::read_to_string(directory.path().join("plan.dxf")).unwrap();
    assert_eq!(source, plan(Some("AC1015")));
    check_room_boundaries(&source, &written);
    for expected in [
        "AcDbHatch",
        "SOLID",
        "11,75 m",
        "19,25",
        "Spolu",
        "1.02 Izba",
    ] {
        assert!(
            written.contains(expected),
            "{expected} in the exported drawing"
        );
    }
    // The fills lie under the architect's lines, the first entities drawn, in a light grey
    // of their own (ACI 254), so the lines and the names over them show; DXF 2000 has no
    // transparency.
    let hatch = written.find("AcDbHatch").expect("a hatch");
    let first_wall = written.find("LWPOLYLINE").expect("the walls");
    assert!(hatch < first_wall, "the fills are drawn first");
    assert!(written[..first_wall].contains("\n 62\n254\n"), "light grey");
    // Only the two fills: the names and areas keep the colour of the layer of the rooms.
    assert_eq!(written.matches("\n 62\n254\n").count(), 2, "texts not grey");
    assert!(!written.contains("\n440\n"), "no transparency in DXF 2000");
    let reopened = bridge.execute(&mut app, import(&output), false).unwrap();
    assert_eq!(hatch_areas(&mut bridge, &mut app, 2), [7.5, 11.75]);
    let shift = &reopened["underlay"]["offset_mm"];
    let labels = bridge
        .execute(
            &mut app,
            ask(
                "underlay_objects",
                json!({"underlay_id": 2, "layer": "areas", "object_kind": "TEXT"}),
            ),
            false,
        )
        .unwrap();
    check_room_texts(&labels["objects"], shift);

    // Refused, naming the room, and nothing is drawn.
    let undo = app.undo_step_count();
    let room = |at_mm: [f64; 2], name: &str| json!({"at_mm": at_mm, "name": name});
    for (rooms, target) in [
        (
            json!([
                room(at([500.0, 2500.0]), "A"),
                room(at([3500.0, 500.0]), "B")
            ]),
            "rooms[1]",
        ),
        (json!([room(at([-9000.0, -9000.0]), "A")]), "rooms[0]"),
        (json!([room(at([500.0, 2500.0]), "  ")]), "rooms[0]"),
        // On the outline of the column: no room of its own, neither the column's nor A's.
        (json!([room(at([1000.0, 1200.0]), "A")]), "rooms[0]"),
        (json!([]), "rooms"),
    ] {
        let arguments = json!({"underlay_id": 1, "layer": "areas", "rooms": rooms});
        assert_eq!(
            bridge
                .execute(&mut app, ask("drawing_rooms", arguments.clone()), false)
                .unwrap_err(),
            "invalid_params",
            "{arguments}"
        );
        let details = take_error_details().unwrap();
        assert_eq!(details["target"], target, "{details}");
    }
    let unknown =
        json!({"underlay_id": 1, "layer": "nowhere", "rooms": [room(at([500.0, 2500.0]), "A")]});
    assert_eq!(
        bridge
            .execute(&mut app, ask("drawing_rooms", unknown), false)
            .unwrap_err(),
        "invalid_params"
    );
    assert_eq!(app.undo_step_count(), undo);

    // Undo takes them all out again: the second import, then the rooms.
    for _ in 0..2 {
        bridge
            .execute(&mut app, Request::Undo { expected: None }, false)
            .unwrap();
    }
    assert_eq!(app.canonical_digest(), digest);
}

fn check_room_boundaries(source: &str, written: &str) {
    use ketchup_model::import::{DxfImportOptions, read_dxf_underlay};

    // Both walls, the column and the original label, including their handles.
    let (_, entities) = source.split_once("2\nENTITIES\n").unwrap();
    let original = entities.strip_suffix("0\nENDSEC\n0\nEOF\n").unwrap();
    assert_eq!(written.matches(original).count(), 1);
    assert_eq!(written.matches("\n8\nwalls\n").count(), 3);

    let drawing = read_dxf_underlay(written.as_bytes(), DxfImportOptions::new(None)).unwrap();
    let layer = drawing
        .layers
        .iter()
        .position(|name| name == "areas")
        .unwrap();
    let fills = drawing.lines.layers()[layer].fills();
    assert_eq!(fills.len(), 2);
    let [dx, dy] = drawing.offset_mm;
    let at = |x: f64, y: f64| [x - dx, y - dy];
    let check = |ring: &[[f64; 2]], x, y, right, top| {
        let corners = [at(x, y), at(right, y), at(right, top), at(x, top)];
        assert_eq!(ring.len(), 4);
        // Match every edge, regardless of starting corner and winding.
        for i in 0..4 {
            let a = corners[i];
            let b = corners[(i + 1) % 4];
            assert!(
                (0..4).any(|j| {
                    let edge = [ring[j], ring[(j + 1) % 4]];
                    edge == [a, b] || edge == [b, a]
                }),
                "missing {a:?} to {b:?} in {ring:?}"
            );
        }
    };
    let kitchen = fills.iter().find(|f| f.contains(at(500., 2500.))).unwrap();
    assert!(!kitchen.contains(at(1250., 1250.)));
    let mut rings = kitchen.rings();
    check(rings.next().unwrap(), 0., 0., 4000., 3000.);
    check(rings.next().unwrap(), 1000., 1000., 1500., 1500.);
    assert!(rings.next().is_none());
    let room = fills.iter().find(|f| f.contains(at(6000., 1000.))).unwrap();
    let mut rings = room.rings();
    check(rings.next().unwrap(), 5000., 0., 8000., 2500.);
    assert!(rings.next().is_none());
}

/// Read the exported table by position, independent of entity order and the new import offset.
fn check_room_texts(labels: &Value, shift: &Value) {
    let mut table = BTreeMap::<_, BTreeMap<_, _>>::new();
    let mut plan = BTreeMap::new();
    for label in labels.as_array().unwrap() {
        let point = |i: usize| {
            (label["text_anchor_mm"][i].as_f64().unwrap() + shift[i].as_f64().unwrap()).round()
                as i64
        };
        let (x, y) = (point(0), point(1));
        let text = label["text"].as_str().unwrap();
        if x > 8000 {
            assert!(table.entry(-y).or_default().insert(x, text).is_none());
        } else {
            assert!(plan.insert((x, y), text).is_none());
        }
    }
    assert_eq!(
        plan,
        BTreeMap::from([
            ((300, 2600), "Kitchen"),
            ((500, 2500), "1.01 Kuchyňa"),
            ((500, 2350), "11,75 m²"),
            ((6000, 1000), "1.02 Izba"),
            ((6000, 850), "7,50 m²"),
        ])
    );
    let rows: Vec<_> = table
        .into_values()
        .map(|row| row.into_values().collect::<Vec<_>>())
        .collect();
    assert_eq!(
        rows,
        [
            vec!["Č.", "Miestnosť", "Plocha [m²]"],
            vec!["1", "1.01 Kuchyňa", "11,75"],
            vec!["2", "1.02 Izba", "7,50"],
            vec!["Spolu", "19,25"],
        ]
    );
}

/// From DXF 2010 on, the first AutoCAD 2011 reads transparency of, the fills are also 60 %
/// transparent (group 440), so what lies under them shows through a viewer that draws them
/// over it.
#[test]
fn rooms_in_a_dxf_2010_drawing_are_transparent() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, mut bridge, offset) = imported(directory.path(), Some("AC1024"));
    let at = [500.0 - offset[0], 2500.0 - offset[1]];
    bridge
        .execute(
            &mut app,
            ask(
                "drawing_rooms",
                json!({"layer": "areas", "rooms": [{"at_mm": at, "name": "Kitchen"}]}),
            ),
            false,
        )
        .unwrap();
    let output = directory.path().join("areas.dxf");
    bridge
        .execute(
            &mut app,
            ask(
                "drawing_export",
                json!({"path": output.display().to_string()}),
            ),
            false,
        )
        .unwrap();
    let written = std::fs::read_to_string(&output).unwrap();
    // 0x02000000, a transparency by value, and 40 % of 255 opaque.
    assert!(written.contains("\n440\n33554534\n"), "60 % transparent");
    bridge.execute(&mut app, import(&output), false).unwrap();
    assert_eq!(hatch_areas(&mut bridge, &mut app, 2), [11.75]);
}

/// A DXF 12 drawing has no HATCH: the export says so rather than leaving the fills out.
#[test]
fn rooms_drawn_into_a_dxf_12_drawing_refuse_its_export() {
    let directory = tempfile::tempdir().unwrap();
    let (mut app, mut bridge, offset) = imported(directory.path(), None);
    let at = [500.0 - offset[0], 2500.0 - offset[1]];
    bridge
        .execute(
            &mut app,
            ask(
                "drawing_rooms",
                json!({"layer": "areas", "rooms": [{"at_mm": at, "name": "Kitchen"}]}),
            ),
            false,
        )
        .unwrap();
    let output = directory.path().join("areas.dxf");
    assert_eq!(
        bridge
            .execute(
                &mut app,
                ask(
                    "drawing_export",
                    json!({"path": output.display().to_string()})
                ),
                false,
            )
            .unwrap_err(),
        "drawing_edit_not_writable"
    );
    let details = take_error_details().unwrap();
    assert!(details.to_string().contains("HATCH"), "{details}");
    assert!(!output.exists());
}
