//! `drawing action=remove`: a client takes objects out of an imported drawing by the ids
//! `underlay_objects` gave or by a box, one Undo step; the others keep their ids, an object placed by an
//! insert is refused with the insert to remove instead, and Save and Open keep the edit.

use super::underlay_objects::{DRAWING, ask, imported};
use super::*;
use ketchup_program::CancelToken;

fn top_level(bridge: &mut LiveBridge, app: &mut KetchupApp) -> Vec<(u64, String)> {
    let answer = bridge
        .execute(app, ask("underlay_objects", json!({"limit": 100})), false)
        .unwrap();
    answer["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["id"].as_u64().unwrap(),
                row["handle"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

fn id_of(objects: &[(u64, String)], handle: &str) -> u64 {
    objects.iter().find(|(_, h)| h == handle).unwrap().0
}

#[test]
fn a_client_removes_objects_of_a_drawing_in_one_undo_step_that_save_and_open_keep() {
    let (mut app, mut bridge, offset) = imported(DRAWING);
    let before = top_level(&mut bridge, &mut app);
    assert_eq!(before.len(), 5, "{before:?}");
    let door = id_of(&before, "1F");
    let wall = id_of(&before, "2A");
    let digest = app.canonical_digest();
    let undo = app.undo_step_count();

    // A line the door's insert placed is refused, naming the insert.
    let child = bridge
        .execute(
            &mut app,
            ask("underlay_objects", json!({"object_id": door})),
            false,
        )
        .unwrap()["object"]["child_ids"][0]
        .clone();
    assert_eq!(
        bridge
            .execute(
                &mut app,
                ask("drawing_remove", json!({"object_ids": [child]})),
                false
            )
            .unwrap_err(),
        "invalid_params"
    );
    let details = take_error_details().unwrap();
    assert_eq!(details["details"]["remove_instead"], door, "{details}");
    assert_eq!(app.canonical_digest(), digest);

    let removed = bridge
        .execute(
            &mut app,
            ask("drawing_remove", json!({"object_ids": [door, wall, door]})),
            false,
        )
        .unwrap();
    assert_eq!(removed["removed"], 2, "{removed}");
    assert_eq!(removed["objects_left"], 6);
    assert_eq!(app.undo_step_count(), undo + 1);
    let after = top_level(&mut bridge, &mut app);
    assert_eq!(after.len(), 3, "{after:?}");
    // The others keep their ids.
    for (id, handle) in &after {
        assert_eq!(id_of(&before, handle), *id);
    }
    let summary = bridge
        .execute(&mut app, ask("underlay_objects", json!({})), false)
        .unwrap();
    assert_eq!(summary["kinds"]["INSERT"], json!([1, 1]), "{summary}");
    assert!(summary["layers"].get("walls").is_none(), "{summary}");
    assert_eq!(
        bridge
            .execute(
                &mut app,
                ask("drawing_remove", json!({"object_ids": [wall]})),
                false
            )
            .unwrap_err(),
        "entity_not_found"
    );

    bridge
        .execute(&mut app, Request::Undo { expected: None }, false)
        .unwrap();
    assert_eq!(app.canonical_digest(), digest);
    assert_eq!(top_level(&mut bridge, &mut app), before);
    bridge
        .execute(&mut app, Request::Redo { expected: None }, false)
        .unwrap();
    assert_eq!(top_level(&mut bridge, &mut app), after);

    // By a box: what meets it goes, here the second door.
    let near = [5000.0 - offset[0], -offset[1]];
    let around = |reach: f64| {
        json!([
            [near[0] - reach, near[1] - reach],
            [near[0] + reach, near[1] + reach]
        ])
    };
    let boxed = bridge
        .execute(
            &mut app,
            ask("drawing_remove", json!({"within_mm": around(10.0)})),
            false,
        )
        .unwrap();
    assert_eq!(
        boxed["object_ids"],
        json!([id_of(&before, "20")]),
        "{boxed}"
    );
    let after = top_level(&mut bridge, &mut app);
    assert_eq!(after.len(), 2, "{after:?}");
    assert_eq!(
        bridge
            .execute(
                &mut app,
                ask("drawing_remove", json!({"within_mm": around(10.0)})),
                false
            )
            .unwrap_err(),
        "entity_not_found",
        "nothing is left there"
    );
    assert_eq!(
        bridge
            .execute(
                &mut app,
                ask(
                    "drawing_remove",
                    json!({"object_ids": [after[0].0], "within_mm": around(1.0)})
                ),
                false
            )
            .unwrap_err(),
        "invalid_params"
    );
    let edited = app.canonical_digest();

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plan.ketchup");
    app.remember_recent_file(&path);
    bridge
        .execute(
            &mut app,
            Request::SaveAs {
                expected: None,
                path: path.display().to_string(),
            },
            false,
        )
        .unwrap();
    drop(bridge);
    drop(app);
    let (mut opened, mut bridge) = setup();
    bridge
        .execute(
            &mut opened,
            Request::Open {
                expected: None,
                path: path.display().to_string(),
            },
            false,
        )
        .unwrap();
    assert_eq!(opened.canonical_digest(), edited);
    assert_eq!(top_level(&mut bridge, &mut opened), after);
}

fn row(bridge: &mut LiveBridge, app: &mut KetchupApp, id: &Value) -> Value {
    bridge
        .execute(
            app,
            ask("underlay_objects", json!({"object_id": id})),
            false,
        )
        .unwrap()["object"]
        .clone()
}

fn close(value: &Value, want: [[f64; 2]; 2]) -> bool {
    let got: [[f64; 2]; 2] = serde_json::from_value(value.clone()).unwrap();
    got.iter()
        .flatten()
        .zip(want.iter().flatten())
        .all(|(got, want)| (got - want).abs() < 1e-6)
}

#[test]
fn a_client_draws_moves_and_copies_objects_of_a_drawing_in_document_millimetres() {
    let (mut app, mut bridge, _) = imported(DRAWING);
    let before = top_level(&mut bridge, &mut app);
    let undo = app.undo_step_count();

    assert_eq!(
        bridge
            .execute(
                &mut app,
                ask(
                    "drawing_draw",
                    json!({"layer": "roof", "shapes": [{"shape": "line", "points_mm": [[0, 0], [1, 0]]}]})
                ),
                false
            )
            .unwrap_err(),
        "invalid_params"
    );
    assert_eq!(take_error_details().unwrap()["details"]["layer"], "roof");
    assert_eq!(
        bridge
            .execute(
                &mut app,
                ask(
                    "drawing_draw",
                    json!({"layer": "walls", "shapes": [{"shape": "circle", "center_mm": [0, 0], "radius_mm": -1}]})
                ),
                false
            )
            .unwrap_err(),
        "invalid_params"
    );
    assert_eq!(take_error_details().unwrap()["details"]["shape_index"], 0);

    let drawn = bridge
        .execute(
            &mut app,
            ask(
                "drawing_draw",
                json!({"layer": "walls", "shapes": [
                    {"shape": "line", "points_mm": [[100, 1000], [600, 1000]]},
                    {"shape": "text", "anchor_mm": [100, 1200], "height_mm": 50, "text": "Spálňa"},
                ]}),
            ),
            false,
        )
        .unwrap();
    assert_eq!(app.undo_step_count(), undo + 1);
    let [line, text] = [
        drawn["object_ids"][0].clone(),
        drawn["object_ids"][1].clone(),
    ];
    let line_row = row(&mut bridge, &mut app, &line);
    assert_eq!(line_row["kind"], "LINE", "{line_row}");
    assert_eq!(line_row["layer"], "walls");
    assert!(
        close(&line_row["bounds_mm"], [[100.0, 1000.0], [600.0, 1000.0]]),
        "{line_row}"
    );
    let text_row = row(&mut bridge, &mut app, &text);
    assert_eq!(text_row["texts"][0]["text"], "Spálňa", "{text_row}");
    assert!(close(
        &json!([text_row["texts"][0]["anchor_mm"], [0, 0]]),
        [[100.0, 1200.0], [0.0, 0.0]]
    ));
    assert_eq!(top_level(&mut bridge, &mut app).len(), before.len() + 2);

    // Turned a quarter about its start and moved up: it stands from (100, 1100) to (100, 1600).
    let moved = bridge
        .execute(
            &mut app,
            ask(
                "drawing_move",
                json!({"object_ids": [line], "rotate_deg": 90, "about_mm": [100, 1000], "by_mm": [0, 100]}),
            ),
            false,
        )
        .unwrap();
    assert_eq!(moved["copy"], false, "{moved}");
    assert!(close(
        &row(&mut bridge, &mut app, &line)["bounds_mm"],
        [[100.0, 1100.0], [100.0, 1600.0]]
    ));

    // A mirrored copy of the wall line, and of a door: its block is placed again.
    let wall = id_of(&before, "2A");
    let door = id_of(&before, "1F");
    let copied = bridge
        .execute(
            &mut app,
            ask(
                "drawing_move",
                json!({"object_ids": [wall, door], "mirror_line_mm": [[0, 0], [1, 0]], "copy": true}),
            ),
            false,
        )
        .unwrap();
    let new = copied["new_object_ids"].as_array().unwrap().clone();
    assert_eq!(new.len(), 2, "{copied}");
    let wall_row = row(&mut bridge, &mut app, &json!(wall));
    // Copies come in the order of the ids, the door's first.
    let door_copy = row(&mut bridge, &mut app, &new[0]);
    assert_eq!(door_copy["block"], "DOOR_80", "{door_copy}");
    assert_eq!(door_copy["mirrored"], true);
    let copy_row = row(&mut bridge, &mut app, &new[1]);
    let [[x0, y0], [x1, y1]]: [[f64; 2]; 2] =
        serde_json::from_value(wall_row["bounds_mm"].clone()).unwrap();
    assert!(
        close(&copy_row["bounds_mm"], [[x0, -y1], [x1, -y0]]),
        "{copy_row}"
    );
    let summary = bridge
        .execute(&mut app, ask("underlay_objects", json!({})), false)
        .unwrap();
    assert_eq!(summary["kinds"]["INSERT"], json!([3, 3]), "{summary}");
    assert_eq!(app.undo_step_count(), undo + 3);

    assert_eq!(
        bridge
            .execute(
                &mut app,
                ask("drawing_move", json!({"object_ids": [wall]})),
                false
            )
            .unwrap_err(),
        "invalid_params",
        "a move needs a map"
    );
    for _ in 0..3 {
        bridge
            .execute(&mut app, Request::Undo { expected: None }, false)
            .unwrap();
    }
    assert_eq!(top_level(&mut bridge, &mut app), before);
}

/// 2D-2: `drawing action=trim/extend/offset` on straight lines, in document millimetres:
/// trim cuts back to the crossing line, extend reaches on to it, offset adds a parallel
/// line; one Undo step each, and anything but a straight line is refused with its id.
#[test]
fn a_client_trims_extends_and_offsets_lines_of_a_drawing() {
    let (mut app, mut bridge, _) = imported(DRAWING);
    let before = top_level(&mut bridge, &mut app);
    let undo = app.undo_step_count();
    let drawn = bridge
        .execute(
            &mut app,
            ask(
                "drawing_draw",
                json!({"layer": "walls", "shapes": [
                    {"shape": "line", "points_mm": [[5000, 5000], [6000, 5000]]},
                    {"shape": "line", "points_mm": [[5500, 4500], [5500, 5500]]},
                    {"shape": "line", "points_mm": [[5100, 5300], [5200, 5300]]},
                ]}),
            ),
            false,
        )
        .unwrap();
    let [long, cross, short] = [0, 1, 2].map(|index| drawn["object_ids"][index].clone());
    let mut edit = |app: &mut KetchupApp, method: &str, args: Value| {
        bridge.execute(app, ask(method, args), false)
    };
    let one_new = |answer: &Value| {
        let new = answer["new_object_ids"].as_array().unwrap();
        assert_eq!(new.len(), 1, "{answer}");
        new[0].clone()
    };

    let trimmed = edit(
        &mut app,
        "drawing_trim",
        json!({"object_id": long, "at_mm": [5800, 5000]}),
    )
    .unwrap();
    // The line keeps its id (review 2026-10-29 CD-61).
    assert_eq!(trimmed["new_object_ids"], json!([]), "{trimmed}");
    let left = long;
    let extended = edit(
        &mut app,
        "drawing_extend",
        json!({"object_id": short, "at_mm": [5190, 5301]}),
    )
    .unwrap();
    assert_eq!(extended["new_object_ids"], json!([]), "{extended}");
    let reached = short;
    let offset = edit(
        &mut app,
        "drawing_offset",
        json!({"object_id": cross, "at_mm": [5900, 5000], "distance_mm": 100}),
    )
    .unwrap();
    let parallel = one_new(&offset);
    let door = id_of(&before, "1F");
    assert_eq!(
        edit(
            &mut app,
            "drawing_trim",
            json!({"object_id": door, "at_mm": [0, 0]})
        )
        .unwrap_err(),
        "invalid_params"
    );
    assert_eq!(take_error_details().unwrap()["details"]["object_id"], door);
    assert_eq!(app.undo_step_count(), undo + 4);

    for (id, want) in [
        (&left, [[5000.0, 5000.0], [5500.0, 5000.0]]),
        (&reached, [[5100.0, 5300.0], [5500.0, 5300.0]]),
        (&parallel, [[5600.0, 4500.0], [5600.0, 5500.0]]),
    ] {
        let found = row(&mut bridge, &mut app, id);
        assert_eq!(found["kind"], "LINE", "{found}");
        assert_eq!(found["layer"], "walls");
        assert!(close(&found["bounds_mm"], want), "{found}");
    }

    for _ in 0..4 {
        bridge
            .execute(&mut app, Request::Undo { expected: None }, false)
            .unwrap();
    }
    assert_eq!(top_level(&mut bridge, &mut app), before);
}

/// `drawing action=export`: a drawing with a door taken out, its wall moved with the
/// dimension beginning at it, which so keeps the block it was read with, and a line drawn
/// is written as DXF; the file imported again holds the objects of each kind and layer the
/// edited drawing holds, the file it was imported from is unchanged, and a source that is
/// not the drawing is refused.
#[test]
fn a_client_exports_the_edited_drawing_as_a_dxf_that_imports_as_edited() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("plan.dxf");
    std::fs::write(&source, DRAWING).unwrap();
    let (_, mut bridge) = setup();
    let mut app = KetchupApp::with_catalog_and_initial_box(crate::LocaleCatalog::english(), false);
    app.selection.clear();
    let import = |path: &std::path::Path| Request::Import {
        expected: None,
        path: path.display().to_string(),
        unit: None,
        as_underlay: true,
        revision_of: None,
        code_page: None,
    };
    bridge.execute(&mut app, import(&source), false).unwrap();
    let objects = top_level(&mut bridge, &mut app);
    let door = id_of(&objects, "1F");
    let [wall, dimension] = ["2A", "3B"].map(|handle| id_of(&objects, handle));
    for (method, arguments) in [
        ("drawing_remove", json!({"object_ids": [door]})),
        (
            "drawing_move",
            json!({"object_ids": [wall, dimension], "by_mm": [0, 300]}),
        ),
        (
            "drawing_draw",
            json!({"layer": "walls", "shapes": [{"shape": "line", "points_mm": [[0, 1000], [3000, 1000]]}]}),
        ),
    ] {
        bridge
            .execute(&mut app, ask(method, arguments), false)
            .unwrap();
    }
    let edited = bridge
        .execute(&mut app, ask("underlay_objects", json!({})), false)
        .unwrap();
    let digest = app.canonical_digest();

    let output = directory.path().join("edited.dxf");
    let answer = bridge
        .execute(
            &mut app,
            ask(
                "drawing_export",
                json!({"path": output.display().to_string()}),
            ),
            false,
        )
        .unwrap();
    assert_eq!(
        answer["changes"],
        json!({"removed": 1, "moved": 2, "stretched": 0, "reshaped": 0, "added": 1}),
        "{answer}"
    );
    // The source is the file imported: no entity read as other lines, none added (review
    // 2026-11-04 CD-140).
    assert_eq!(answer["changed_in_file"], 0, "{answer}");
    assert_eq!(answer["added_in_file"], 0, "{answer}");
    assert_eq!(app.canonical_digest(), digest);
    assert_eq!(std::fs::read_to_string(&source).unwrap(), DRAWING);
    let written = std::fs::read_to_string(&output).unwrap();
    // The block the removed door placed stays, as the other door still places it.
    assert!(written.contains("DOOR_80") && written.contains("1.01 Kitchen"));

    bridge.execute(&mut app, import(&output), false).unwrap();
    let again = bridge
        .execute(
            &mut app,
            ask("underlay_objects", json!({"underlay_id": 2})),
            false,
        )
        .unwrap();
    assert_eq!(again["kinds"], edited["kinds"], "{again}\n{edited}");
    assert_eq!(again["layers"], edited["layers"], "{again}\n{edited}");

    assert_eq!(answer.get("dwg_version"), None, "{answer}");
    // To a .dwg path the same drawing is written as DWG, of the one version it writes,
    // and the answer says which (review 2026-10-31 P3: it was AC1032 unsaid).
    let dwg = directory.path().join("edited.dwg");
    let answer = bridge
        .execute(
            &mut app,
            ask(
                "drawing_export",
                json!({"underlay_id": 1, "path": dwg.display().to_string()}),
            ),
            false,
        )
        .unwrap();
    assert_eq!(
        answer["dwg_version"],
        ketchup_dwg::WRITTEN_VERSION,
        "{answer}"
    );
    bridge.execute(&mut app, import(&dwg), false).unwrap();
    let from_dwg = bridge
        .execute(
            &mut app,
            ask("underlay_objects", json!({"underlay_id": 3})),
            false,
        )
        .unwrap();
    assert_eq!(from_dwg["kinds"], edited["kinds"], "{from_dwg}\n{edited}");

    // Another drawing named as the source, its wall of another handle, is refused, and
    // nothing is written. One whose entities only read differently is bound again by
    // their handles (review 2026-11-02 CD-120).
    let other = directory.path().join("other.dxf");
    let refused = directory.path().join("refused.dxf");
    let mut export_from = |source: &str| {
        std::fs::write(&other, source).unwrap();
        bridge.execute(
            &mut app,
            ask(
                "drawing_export",
                json!({"underlay_id": 1, "path": refused.display().to_string(), "source": other.display().to_string()}),
            ),
            false,
        )
    };
    assert_eq!(
        export_from(&DRAWING.replace("\n5\n", "\n5\nF")).unwrap_err(),
        "drawing_source_unavailable"
    );
    assert!(!refused.exists());
    // The moved wall alone of another handle was deleted in the file: that edit is named
    // and refused. A text not edited that the file no longer has is left out, and said
    // (review 2026-11-04 r19 P3: it refused the whole drawing).
    assert_eq!(
        export_from(&DRAWING.replace("5\n2A\n", "5\n2B\n")).unwrap_err(),
        "drawing_edit_not_writable"
    );
    let details = take_error_details().unwrap_or_default().to_string();
    assert!(
        details.contains("handle 2A") && details.contains("no longer in the file"),
        "{details}"
    );
    assert!(!refused.exists());
    let text = "0\nMTEXT\n5\n4D\n8\nrooms\n10\n200\n20\n200\n40\n100\n1\n1.01 Kitchen 12,5 m2\n";
    assert!(DRAWING.contains(text));
    let answer = export_from(&DRAWING.replacen(text, "", 1)).unwrap();
    assert_eq!(answer["removed_in_file"], 1, "{answer}");
    assert!(
        !std::fs::read_to_string(&refused)
            .unwrap()
            .contains("1.01 Kitchen")
    );

    // Review 2026-11-09 CD-300: the hint told the AI to have the user press Discard, but
    // an export by the AI left the window none, and the AI had no Discard of its own. The
    // refusal names the objects in its details, the window offers Discard for them, and
    // `discard_refused` lets them go, keeping the other edits.
    std::fs::remove_file(&refused).unwrap();
    assert_eq!(
        export_from(&DRAWING.replace("5\n2A\n", "5\n2B\n")).unwrap_err(),
        "drawing_edit_not_writable"
    );
    let details = take_error_details().unwrap_or_default();
    assert_eq!(details["details"]["object_ids"], json!([wall]), "{details}");
    assert_eq!(
        app.file.activity.underlay.refused_edit,
        Some((
            ketchup_model::underlay::UnderlayId(1),
            vec![u32::try_from(wall).unwrap()]
        ))
    );
    assert!(app.digest.contains("Discard"), "{}", app.digest);
    let answer = bridge
        .execute(
            &mut app,
            ask("drawing_discard_refused", json!({"underlay_id": 1})),
            false,
        )
        .unwrap();
    assert_eq!(answer["object_ids"], json!([wall]), "{answer}");
    assert_eq!(app.file.activity.underlay.refused_edit, None);
    let objects = bridge
        .execute(
            &mut app,
            ask("underlay_objects", json!({"underlay_id": 1})),
            false,
        )
        .unwrap();
    assert_eq!(objects["kinds"], edited["kinds"], "{objects}\n{edited}");
    std::fs::write(&other, DRAWING.replace("5\n2A\n", "5\n2B\n")).unwrap();
    let answer = bridge
        .execute(
            &mut app,
            ask(
                "drawing_export",
                json!({"underlay_id": 1, "path": refused.display().to_string(), "source": other.display().to_string()}),
            ),
            false,
        )
        .unwrap();
    // The removed door, the moved dimension and the line drawn are still written; only the
    // move of the wall went.
    assert_eq!(
        answer["changes"],
        json!({"removed": 1, "moved": 1, "stretched": 0, "reshaped": 0, "added": 1}),
        "{answer}"
    );
    // Named by id, without an export refused before; an object with no edit is refused.
    assert_eq!(
        bridge
            .execute(
                &mut app,
                ask(
                    "drawing_discard_refused",
                    json!({"underlay_id": 1, "object_ids": [wall]}),
                ),
                false,
            )
            .unwrap_err(),
        "entity_not_found"
    );
    assert_eq!(
        bridge
            .execute(
                &mut app,
                ask("drawing_discard_refused", json!({"underlay_id": 1})),
                false,
            )
            .unwrap_err(),
        "invalid_params"
    );
}

/// Each reason a drawing is not written back has a code of its own whose hint repairs
/// it, not one `export_failed` for all (review 2026-10-29 CD-72).
#[test]
fn a_drawing_export_refusal_has_the_code_of_its_cause() {
    use crate::app::underlay_export::UnderlayExportError as Error;
    use crate::export_bundle::ExportTransactionError;
    use ketchup_application::program_isolation::{UnderlayWorkerError, WorkerUnavailable};
    use ketchup_model::import::DxfEditRefusal;
    use ketchup_model::underlay::UnderlayId;
    use ketchup_scheduler::protocol::{DwgRefusal, UnderlayRefusal};
    use ketchup_scheduler::underlay_reading::UnderlayReadError;

    let refused = |refusal| {
        Error::Worker(UnderlayWorkerError::Read(UnderlayReadError::Refused(
            refusal,
        )))
    };
    let path = std::path::PathBuf::from("C:/plans/plan.dxf");
    let dwg = DwgRefusal::NothingRead { diagnostic: None };
    for (error, code) in [
        (Error::NoSource(UnderlayId(1)), "drawing_source_unavailable"),
        (Error::NoLines(UnderlayId(1)), "drawing_source_unavailable"),
        (
            refused(UnderlayRefusal::NotWritten(DxfEditRefusal::NotTheSource)),
            "drawing_source_unavailable",
        ),
        (
            refused(UnderlayRefusal::NotWritten(DxfEditRefusal::ReadDifferently)),
            "drawing_source_unavailable",
        ),
        (
            refused(UnderlayRefusal::File {
                path: path.clone(),
                report: "gone".into(),
            }),
            "drawing_source_unavailable",
        ),
        (
            refused(UnderlayRefusal::Dwg(dwg.clone())),
            "drawing_source_unavailable",
        ),
        // Review 2026-10-31 P3: the source is the right one, so passing it again
        // repairs nothing.
        (
            refused(UnderlayRefusal::NotWritten(DxfEditRefusal::Malformed)),
            "drawing_source_unwritable",
        ),
        (
            refused(UnderlayRefusal::NotWritten(DxfEditRefusal::TooLarge)),
            "drawing_source_unwritable",
        ),
        (
            refused(UnderlayRefusal::Dwg(DwgRefusal::DxfTooLarge { limit: 1 })),
            "drawing_source_unwritable",
        ),
        (
            refused(UnderlayRefusal::Dwg(DwgRefusal::TooManyPairs { limit: 1 })),
            "drawing_source_unwritable",
        ),
        (
            refused(UnderlayRefusal::DwgWrite(dwg)),
            "dwg_conversion_failed",
        ),
        (
            refused(UnderlayRefusal::NotWritten(DxfEditRefusal::NoHandle {
                object: 4,
            })),
            "drawing_edit_not_writable",
        ),
        (
            refused(UnderlayRefusal::NotWritten(DxfEditRefusal::NotMappable {
                object: 4,
                kind: "HATCH".into(),
            })),
            "drawing_edit_not_writable",
        ),
        // Review 2026-11-04 r19 CD-163: undoing that one edit repairs it.
        (
            refused(UnderlayRefusal::NotWritten(DxfEditRefusal::ChangedInFile {
                object: 4,
                handle: 0xA3,
                kind: "TEXT".into(),
                edit: ketchup_model::import::EditOfObject::Moved,
                difference: ketchup_model::import::Difference::Text,
                was_mm: Some([500, 500]),
                now_mm: Some([5000, 500]),
            })),
            "drawing_edit_not_writable",
        ),
        // Review 2026-11-07 r26 P3: every text too long is named at once.
        (
            refused(UnderlayRefusal::NotWritten(DxfEditRefusal::Several(
                [0xB1, 0xB2]
                    .map(|handle| DxfEditRefusal::TextTooLong {
                        kind: "TEXT".into(),
                        handle,
                        code: 1,
                        characters: 2800,
                        written: ketchup_model::import::TextWritten::Escaped,
                    })
                    .into(),
            ))),
            "drawing_text_too_long",
        ),
        // Review 2026-11-09 CD-301: a text of the file and one drawn in Kečup together
        // were told to press a Discard that is not there.
        (
            refused(UnderlayRefusal::NotWritten(DxfEditRefusal::Several(vec![
                DxfEditRefusal::TextTooLong {
                    kind: "TEXT".into(),
                    handle: 0xB1,
                    code: 1,
                    characters: 2800,
                    written: ketchup_model::import::TextWritten::Escaped,
                },
                DxfEditRefusal::DrawnTextTooLong {
                    starts: "Poznámka".into(),
                    characters: 2600,
                    written: None,
                },
            ]))),
            "drawing_text_too_long",
        ),
        (
            refused(UnderlayRefusal::NotWritten(DxfEditRefusal::Several(vec![
                DxfEditRefusal::DrawnTextTooLong {
                    starts: "Poznámka".into(),
                    characters: 2600,
                    written: None,
                },
                DxfEditRefusal::Several(vec![DxfEditRefusal::TextTooLong {
                    kind: "MTEXT".into(),
                    handle: 0xB2,
                    code: 3,
                    characters: 2800,
                    written: ketchup_model::import::TextWritten::CodePage,
                }]),
            ]))),
            "drawing_text_too_long",
        ),
        // An edit Discard repairs among them: the code whose hint tells of Discard.
        (
            refused(UnderlayRefusal::NotWritten(DxfEditRefusal::Several(vec![
                DxfEditRefusal::DrawnTextTooLong {
                    starts: "Poznámka".into(),
                    characters: 2600,
                    written: None,
                },
                DxfEditRefusal::NoHandle { object: 4 },
            ]))),
            "drawing_edit_not_writable",
        ),
        (
            Error::Worker(UnderlayWorkerError::Unavailable(
                WorkerUnavailable::NotInstalled,
            )),
            "drawing_worker_failed",
        ),
        (
            Error::Worker(UnderlayWorkerError::Read(UnderlayReadError::MemoryLimit)),
            "drawing_worker_failed",
        ),
        (Error::SameAsSource(path.clone()), "drawings_target_exists"),
        (
            Error::Publish(ExportTransactionError::changed(&path)),
            "drawings_target_exists",
        ),
        (
            Error::Io(std::io::Error::other("disk full")),
            "drawings_write_failed",
        ),
    ] {
        let answer = crate::live_bridge::drawing_edit::drawing_export_code(&error);
        assert_eq!(answer, code, "{error}");
        assert!(
            ketchup_application::rejections::HOST_REJECTIONS
                .iter()
                .any(|rejection| rejection.code == answer),
            "{answer}"
        );
    }
}

/// A drawing imported from `plan.dxf` with its wall taken out, beside `other.dxf`.
fn edited_beside_another_file() -> (
    tempfile::TempDir,
    std::path::PathBuf,
    std::path::PathBuf,
    KetchupApp,
    LiveBridge,
) {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("plan.dxf");
    std::fs::write(&source, DRAWING).unwrap();
    let other = directory.path().join("other.dxf");
    std::fs::write(&other, "not a drawing").unwrap();
    let (_, mut bridge) = setup();
    let mut app = KetchupApp::with_catalog_and_initial_box(crate::LocaleCatalog::english(), false);
    app.selection.clear();
    bridge
        .execute(
            &mut app,
            Request::Import {
                expected: None,
                path: source.display().to_string(),
                unit: None,
                as_underlay: true,
                revision_of: None,
                code_page: None,
            },
            false,
        )
        .unwrap();
    let wall = id_of(&top_level(&mut bridge, &mut app), "2A");
    bridge
        .execute(
            &mut app,
            ask("drawing_remove", json!({"object_ids": [wall]})),
            false,
        )
        .unwrap();
    (directory, source, other, app, bridge)
}

/// Review 2026-10-29 SEC-60: a client's drawing export replaces no file, least of all the
/// one the drawing was imported from.
#[test]
fn a_client_exporting_a_drawing_replaces_neither_its_source_nor_another_file() {
    let (directory, source, other, mut app, mut bridge) = edited_beside_another_file();
    // The source, the source spelled another way and any other file are refused.
    let respelled = directory.path().join(".").join("plan.dxf");
    for path in [&source, &respelled, &other] {
        assert_eq!(
            bridge
                .execute(
                    &mut app,
                    ask(
                        "drawing_export",
                        json!({"path": path.display().to_string()})
                    ),
                    false,
                )
                .unwrap_err(),
            "drawings_target_exists",
            "{}",
            path.display()
        );
    }
    assert_eq!(std::fs::read_to_string(&source).unwrap(), DRAWING);
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "not a drawing");
    // The client is told how to ask the user (owner decision R1.2).
    let kept = ask(
        "drawing_export",
        json!({"path": other.display().to_string()}),
    );
    assert_eq!(
        bridge.execute(&mut app, kept, false).unwrap_err(),
        "drawings_target_exists"
    );
    let details = take_error_details().unwrap().to_string();
    assert!(details.contains("replace: true"), "{details}");
}

/// Owner decision R1.2 (review 2026-11-19 og): with replace a client's drawing export
/// replaces another file once the user agrees in the window, as every export asks; a
/// refusal keeps it, and the drawing's source is never asked about nor replaced.
#[test]
fn a_client_replaces_another_file_with_the_drawing_once_the_user_agrees() {
    let (_directory, source, other, app, mut bridge) = edited_beside_another_file();
    let replace = |path: &std::path::Path| {
        ask(
            "drawing_export",
            json!({"path": path.display().to_string(), "replace": true}),
        )
    };
    let declining = crate::dialogs::ScriptedFileDialogs::new();
    let asked = declining.clone();
    let mut app = app.with_dialogs(Box::new(declining));
    assert_eq!(
        once_the_user_answered(&mut app, &mut bridge, replace(&other)).unwrap_err(),
        "drawings_replace_declined"
    );
    assert_eq!(asked.high_risk_prompts().len(), 1);
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "not a drawing");

    let agreeing = crate::dialogs::ScriptedFileDialogs::new().always_confirm_high_risk_as(7);
    let probe = agreeing.clone();
    let mut app = app.with_dialogs(Box::new(agreeing));
    assert_eq!(
        bridge
            .execute(&mut app, replace(&source), false)
            .unwrap_err(),
        "drawings_target_exists"
    );
    assert!(
        probe.high_risk_prompts().is_empty(),
        "the source is not asked about"
    );
    assert_eq!(std::fs::read_to_string(&source).unwrap(), DRAWING);

    once_the_user_answered(&mut app, &mut bridge, replace(&other))
        .unwrap_or_else(|code| panic!("{code}: {:?}", take_error_details()));
    assert_eq!(probe.high_risk_prompts().len(), 1);
    let written = std::fs::read_to_string(&other).unwrap();
    assert!(
        written.contains("EOF"),
        "the drawing took its place: {written}"
    );
    assert_eq!(std::fs::read_to_string(&source).unwrap(), DRAWING);
}

/// Review 2026-10-29 SEC-60: the window's drawing export never replaces the drawing's
/// source; it replaces only the file the user confirmed, unchanged since, with a new file
/// renamed over it, and a cancelled export leaves it as it was.
#[test]
fn the_window_replaces_only_a_confirmed_unchanged_file_and_never_the_source() {
    let (directory, source, other, mut app, _bridge) = edited_beside_another_file();
    let respelled = directory.path().join(".").join("plan.dxf");
    // The source is refused even when the user confirmed replacing it.
    let id = app.document.current().underlays().next().unwrap().id;
    let confirmed = |path: &std::path::Path| {
        crate::export_bundle::export_target_sha256(path)
            .unwrap()
            .unwrap()
    };
    let error = app
        .export_underlay_dxf_to(
            id,
            None,
            &respelled,
            Some(&confirmed(&respelled)),
            &CancelToken::default(),
        )
        .unwrap_err();
    assert!(
        matches!(
            error,
            crate::app::underlay_export::UnderlayExportError::SameAsSource(_)
        ),
        "{error}"
    );
    assert_eq!(std::fs::read_to_string(&source).unwrap(), DRAWING);

    // A file changed after the user confirmed replacing it is kept.
    let replacing = confirmed(&other);
    std::fs::write(&other, "changed meanwhile").unwrap();
    assert!(
        app.export_underlay_dxf_to(id, None, &other, Some(&replacing), &CancelToken::default())
            .is_err()
    );
    assert_eq!(
        std::fs::read_to_string(&other).unwrap(),
        "changed meanwhile"
    );

    // A file confirmed and unchanged is replaced by the drawing.
    let replacing = confirmed(&other);
    app.export_underlay_dxf_to(id, None, &other, Some(&replacing), &CancelToken::default())
        .unwrap();
    let written = std::fs::read_to_string(&other).unwrap();
    assert!(
        written.contains("DOOR_80") && written.contains("1.01 Kitchen"),
        "{written}"
    );

    // Cancelled, the worker writes nothing: the file is as it was.
    let replacing = confirmed(&other);
    let cancel = CancelToken::default();
    cancel.cancel();
    assert!(
        app.export_underlay_dxf_to(id, None, &other, Some(&replacing), &cancel)
            .is_err()
    );
    assert_eq!(std::fs::read_to_string(&other).unwrap(), written);
    assert_eq!(std::fs::read_to_string(&source).unwrap(), DRAWING);
}

fn exporting_drawing(bridge: &LiveBridge) -> bool {
    matches!(
        bridge.program_check_job,
        Some(super::program_check::ProgramCheckJob::DrawingExport(_))
    )
}

fn queued() -> (
    super::program_dry_run::QueuedReply,
    mpsc::Receiver<Response>,
    Arc<AtomicBool>,
) {
    let (reply, answers) = mpsc::sync_channel(1);
    let cancelled = Arc::new(AtomicBool::new(false));
    let queued = super::program_dry_run::QueuedReply {
        id: 1,
        reply,
        cancelled: Arc::clone(&cancelled),
    };
    (queued, answers, cancelled)
}

/// Review 2026-10-31 MCP-80: a client's drawing export is a job the window polls, named
/// busy while the worker writes, answered in a later poll; cancelled, it writes nothing.
#[test]
fn a_clients_drawing_export_runs_off_the_windows_thread_and_cancels() {
    let (directory, _source, _other, mut app, mut bridge) = edited_beside_another_file();
    let context = egui::Context::default();
    let target = directory.path().join("written.dxf");
    let request = ask(
        "drawing_export",
        json!({"path": target.display().to_string()}),
    );

    let (job, answers, _) = queued();
    bridge.start_drawing_export(&mut app, &context, job, &request, false);
    assert!(
        exporting_drawing(&bridge),
        "the window waited for the worker"
    );
    let busy = serde_json::to_value(bridge.busy_jobs()).unwrap();
    assert_eq!(busy[0]["target"], "drawing_export", "{busy}");
    let deadline = Instant::now() + Duration::from_secs(120);
    let answer = loop {
        if let Ok(answer) = answers.try_recv() {
            break answer;
        }
        assert!(Instant::now() < deadline, "the export did not finish");
        bridge.poll_program_check_job(&mut app, &context);
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    assert!(answer.ok, "{answer:?}");
    assert!(!exporting_drawing(&bridge));
    let written = std::fs::read_to_string(&target).unwrap();
    assert!(written.contains("DOOR_80"), "{written}");

    let cancelled_target = directory.path().join("cancelled.dxf");
    let request = ask(
        "drawing_export",
        json!({"path": cancelled_target.display().to_string()}),
    );
    let (job, answers, cancelled) = queued();
    bridge.start_drawing_export(&mut app, &context, job, &request, false);
    assert!(exporting_drawing(&bridge));
    cancelled.store(true, Ordering::Release);
    bridge.poll_program_check_job(&mut app, &context);
    let answer = answers.try_recv().expect("answered in the same poll");
    assert_eq!(answer.error.as_deref(), Some("request_cancelled"));
    assert!(bridge.program_check_job.is_none());
    assert!(!cancelled_target.exists());
}

/// `drawing action=extrude`: the walls around a room are pulled up with the room cut out,
/// and the room's hatch by its id, each one Undo step written into the program bound to the
/// drawing; a point in nothing closed, both selectors or no height change nothing.
#[test]
fn a_client_pulls_closed_areas_of_a_drawing_up_into_solids() {
    let (mut app, mut bridge, offset) = imported(&super::underlay_objects::walled_room());
    let digest = app.canonical_digest();
    let undo = app.undo_step_count();
    let in_wall = [150.0 - offset[0], 3_000.0 - offset[1]];

    let walls = bridge
        .execute(
            &mut app,
            ask(
                "drawing_extrude",
                json!({"at_mm": in_wall, "height_mm": 2600}),
            ),
            false,
        )
        .unwrap();
    assert_eq!(walls["name"], "AREA_1", "{walls}");
    assert_eq!(walls["bound_to_drawing"], true);
    assert_eq!(app.undo_step_count(), undo + 1);
    let hatch = bridge
        .execute(
            &mut app,
            ask("underlay_objects", json!({"object_kind": "HATCH"})),
            false,
        )
        .unwrap()["objects"][0]["id"]
        .clone();
    let floor = bridge
        .execute(
            &mut app,
            ask(
                "drawing_extrude",
                json!({"object_id": hatch, "height_mm": 30}),
            ),
            false,
        )
        .unwrap();
    assert_eq!(floor["name"], "AREA_2", "{floor}");
    assert_eq!(app.undo_step_count(), undo + 2);
    let source = app.document.current_rule_program().unwrap().source.clone();
    for expected in [
        "AREA_1_SOLID = extrude(\"AREA_1\", profile = AREA_1, distance = 2600)",
        "AREA_2_SOLID = extrude(\"AREA_2\", profile = AREA_2, distance = 30)",
    ] {
        assert!(source.contains(expected), "{expected} in {source}");
    }
    let walls_data = &source[source.find("AREA_1_HOLES = [").unwrap()..];
    assert!(
        walls_data.starts_with("AREA_1_HOLES = [\n    [\n"),
        "the room is a hole: {source}"
    );

    for (arguments, field) in [
        (
            json!({"at_mm": [-50_000, -50_000], "height_mm": 100}),
            "at_mm",
        ),
        (
            json!({"at_mm": in_wall, "object_id": hatch, "height_mm": 100}),
            "at_mm",
        ),
        (json!({"at_mm": in_wall, "height_mm": 0}), "height_mm"),
    ] {
        assert_eq!(
            bridge
                .execute(&mut app, ask("drawing_extrude", arguments.clone()), false)
                .unwrap_err(),
            "invalid_params",
            "{arguments}"
        );
        let details = take_error_details().unwrap();
        assert_eq!(details["target"], field, "{details}");
    }
    assert_eq!(app.undo_step_count(), undo + 2);

    for _ in 0..2 {
        bridge
            .execute(&mut app, Request::Undo { expected: None }, false)
            .unwrap();
    }
    assert_eq!(app.canonical_digest(), digest);
}

/// Review 2026-10-29 UO-63: an area of more corners than one piece of program data holds
/// answers with that cause, not a bare `invalid_params` of no reason.
#[test]
fn a_client_is_told_an_area_has_too_many_corners_to_pull_up() {
    let mut saw = String::from("0\nLWPOLYLINE\n8\nwalls\n90\n4003\n70\n1\n");
    for tooth in 0..2_000_u32 {
        let x = 5 * tooth;
        saw.push_str(&format!("10\n{x}\n20\n0\n10\n{}\n20\n10\n", x + 2));
    }
    saw.push_str("10\n10000\n20\n0\n10\n10000\n20\n2000\n10\n0\n20\n2000\n");
    let (mut app, mut bridge, offset) = imported(&format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n{saw}0\nENDSEC\n0\nEOF\n"
    ));
    let undo = app.undo_step_count();
    let inside = [5_000.0 - offset[0], 1_000.0 - offset[1]];
    let code = bridge
        .execute(
            &mut app,
            ask(
                "drawing_extrude",
                json!({"at_mm": inside, "height_mm": 2600}),
            ),
            false,
        )
        .unwrap_err();
    let details = take_error_details().unwrap();
    assert_eq!(code, "invalid_params", "{details}");
    assert!(
        details["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("corners, more than the 4000")),
        "{details}"
    );
    assert_eq!(app.undo_step_count(), undo);
}
