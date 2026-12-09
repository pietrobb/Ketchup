//! The Layers panel counts what an underlay's tags show: the lines and texts of the whole
//! drawing on its own tag and of one layer on each layer's tag, never "0 occurrences".

use super::*;
use eframe::egui::accesskit::Role;
use egui_kittest::kittest::Queryable;

/// Layer `walls`: four lines and one text; layer `far`: one line. Millimetres.
fn drawing() -> String {
    let line = |layer: &str, [x0, y0, x1, y1]: [i32; 4]| {
        format!("0\nLINE\n8\n{layer}\n10\n{x0}\n20\n{y0}\n11\n{x1}\n21\n{y1}\n")
    };
    let layer = |name: &str| format!("0\nLAYER\n2\n{name}\n70\n0\n62\n7\n6\nCONTINUOUS\n");
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n{}{}0\nENDTAB\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n{}{}{}{}{}\
         0\nTEXT\n8\nwalls\n10\n500\n20\n500\n40\n250\n1\nKitchen\n0\nENDSEC\n0\nEOF\n",
        layer("walls"),
        layer("far"),
        line("walls", [0, 0, 4_000, 0]),
        line("walls", [4_000, 0, 4_000, 3_000]),
        line("walls", [4_000, 3_000, 0, 3_000]),
        line("walls", [0, 3_000, 0, 0]),
        line("far", [10_000, 0, 11_000, 0]),
    )
}

/// Review 2026-10-24 UI-30: the count was of straight pieces, so a layer of arcs and
/// circles counted the chords they are drawn with, not its lines; each drawn entity is
/// one line, a polyline of four sides one too.
#[test]
fn layers_panel_counts_each_arc_circle_and_polyline_as_one_line() {
    let drawing = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n\
         0\nARC\n8\nround\n10\n0\n20\n0\n40\n500\n50\n0\n51\n180\n\
         0\nCIRCLE\n8\nround\n10\n2000\n20\n0\n40\n300\n\
         0\nLWPOLYLINE\n8\nframe\n90\n4\n70\n1\n10\n0\n20\n0\n10\n100\n20\n0\n10\n100\n20\n100\n10\n0\n20\n100\n\
         0\nENDSEC\n0\nEOF\n";
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plan.dxf");
    std::fs::write(&path, drawing).unwrap();
    let dialogs = dialogs::ScriptedFileDialogs::new().queue_import(ImportFormat::Dxf, &path);
    let mut app = KetchupApp::new().with_dialogs(Box::new(dialogs));
    app.document = DocumentStore::new();
    app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);

    let rows = app
        .tag_rows()
        .into_iter()
        .map(|row| row.label)
        .collect::<Vec<_>>();
    for row in ["plan (3 lines)", "round (2 lines)", "frame (1 line)"] {
        assert!(
            rows.iter().any(|label| label == row),
            "no {row:?} in {rows:?}"
        );
    }
}

#[test]
fn layers_panel_counts_the_lines_and_texts_of_an_underlays_tags() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("house.dxf");
    std::fs::write(&path, drawing()).unwrap();
    let dialogs = dialogs::ScriptedFileDialogs::new().queue_import(ImportFormat::Dxf, &path);
    let mut app = KetchupApp::new().with_dialogs(Box::new(dialogs));
    app.document = DocumentStore::new();
    app.dispatch_file_command(AppCommand::ImportDrawingUnderlay);
    assert_eq!(
        app.document.current().underlays().count(),
        1,
        "{}",
        app.action_digest()
    );

    let mut harness = egui_kittest::Harness::builder()
        .with_size(Vec2::new(1600.0, 1200.0))
        .with_step_dt(1.0 / 60.0)
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
    harness.run_steps(3);
    for row in [
        "house (5 lines, 1 text)",
        "walls (4 lines, 1 text)",
        "far (1 line)",
    ] {
        assert!(
            harness
                .query_by_role_and_label(Role::CheckBox, row)
                .is_some(),
            "no Layers row {row:?}"
        );
    }
    assert!(harness.query_by_label("house (0 occurrences)").is_none());

    // Peťo Brieda 2026-12-08, point 13: one line per layer. The drawing's name
    // heads its layers once, each layer below it is indented and named by itself,
    // and what can be done with a layer waits in the menu at the end of its line.
    let catalog = LocaleCatalog::english();
    let named =
        |key: &str, name: &str| catalog.format(key, &BTreeMap::from([("name", name.to_owned())]));
    let drawing_row = harness
        .get_by_role_and_label(Role::CheckBox, "house (5 lines, 1 text)")
        .rect();
    let far_row = harness
        .get_by_role_and_label(Role::CheckBox, "far (1 line)")
        .rect();
    assert!(far_row.left() > drawing_row.left() + 4.0, "{far_row:?}");
    let far_menu = harness
        .get_by_role_and_label(Role::Button, &named("tags-actions", "house · far"))
        .rect();
    assert!(
        far_row.y_range().contains(far_menu.center().y),
        "{far_menu:?}"
    );
    assert!(far_menu.left() > far_row.right(), "{far_menu:?}");
    for key in ["tags-isolate", "tags-delete", "tags-rename"] {
        assert!(harness.query_by_label(&named(key, "house · far")).is_none());
    }
    harness
        .get_by_role_and_label(Role::Button, &named("tags-actions", "house · far"))
        .click();
    harness.run_steps(2);
    for key in [
        "tags-isolate",
        "tags-select",
        "tags-assign-selection",
        "tags-remove-selection",
        "tags-rename",
        "tags-clear",
        "tags-delete",
    ] {
        assert!(
            harness
                .query_by_role_and_label(Role::Button, &named(key, "house · far"))
                .is_some(),
            "{key}"
        );
    }
    harness.key_press(eframe::egui::Key::Escape);
    harness.run_steps(2);
    assert!(
        harness
            .query_by_label(&named("tags-isolate", "house · far"))
            .is_none()
    );

    // Point 13: while the pointer is over a layer's row, all objects of that layer are
    // drawn highlighted in the drawing, and only they; the drawing's row holds all of
    // its layers. Leaving the row takes the highlight away.
    let preselected = |harness: &egui_kittest::Harness<'_, KetchupApp>| {
        harness
            .state()
            .preselected_underlay_objects()
            .into_iter()
            .map(|(_, objects)| objects.len())
            .sum::<usize>()
    };
    let away = |harness: &mut egui_kittest::Harness<'_, KetchupApp>| {
        harness
            .input_mut()
            .events
            .push(eframe::egui::Event::PointerMoved(eframe::egui::pos2(
                800.0, 5.0,
            )));
        harness.run_steps(2);
    };
    away(&mut harness);
    assert_eq!(preselected(&harness), 0);
    for (row, objects) in [
        ("far (1 line)", 1),
        ("walls (4 lines, 1 text)", 5),
        ("house (5 lines, 1 text)", 6),
    ] {
        harness.get_by_role_and_label(Role::CheckBox, row).hover();
        harness.run_steps(2);
        assert_eq!(preselected(&harness), objects, "{row}");
    }
    harness
        .get_by_role_and_label(Role::CheckBox, "far (1 line)")
        .hover();
    harness.run_steps(2);
    let state = harness.state();
    let snapshot = state.document.current();
    let underlay = snapshot.underlays().next().unwrap();
    let lines = state.cached_underlay_lines(underlay).unwrap();
    for (_, objects) in state.preselected_underlay_objects() {
        for object in objects {
            let object = &lines.objects().objects[object as usize];
            assert_eq!(lines.objects().layer_name(object), "far");
        }
    }
    away(&mut harness);
    assert_eq!(preselected(&harness), 0, "the pointer left the rows");

    // The row still turns the layer off, and its count stays while it is hidden.
    harness
        .get_by_role_and_label(Role::CheckBox, "far (1 line)")
        .click();
    harness.run_steps(2);
    let far = harness
        .state()
        .document
        .current()
        .tags()
        .find(|tag| tag.name() == "house · far")
        .map(|tag| tag.visible());
    assert_eq!(far, Some(false));
    assert!(
        harness
            .query_by_role_and_label(Role::CheckBox, "house (5 lines, 1 text)")
            .is_some()
    );
    assert!(
        harness
            .query_by_role_and_label(Role::CheckBox, "far (1 line)")
            .is_some()
    );

    // The Slovak row names the same counts.
    let slovak = LocaleCatalog::slovak();
    let counts =
        |key: &str, count: &str| slovak.format(key, &BTreeMap::from([("count", count.to_owned())]));
    assert_eq!(
        slovak.format(
            "tags-row-underlay",
            &BTreeMap::from([
                ("name", "dom".to_owned()),
                (
                    "counts",
                    [
                        counts("tags-count-lines", "5"),
                        counts("tags-count-texts", "1")
                    ]
                    .join(", ")
                ),
            ])
        ),
        "dom (čiar: 5, textov: 1)"
    );
}
