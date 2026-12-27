//! Idea 245 (Industruino, 2026-12-27): to print one part an AI had to hide every other
//! layer in the user's window and show them again. `parts` and `tags` of an export
//! choose what it writes and leave the window as it is.

use super::*;
use crate::live_bridge::program_check::ProgramCheckJob;
use crate::live_bridge::program_dry_run::QueuedReply;

const SOURCE: &str = "box('base', (100, 80, 10), tags=['body'])\n\
    box('lid', (40, 30, 5), at=(0, 0, 10), tags=['cover', 'print'])\n\
    clip = box('clip', (7, 6, 5), at=(200, 0, 0), tags=['print'])\n\
    holder = component('holder', [clip])\n\
    instance('second', holder, at=(0, 50, 0))\n";

fn export(path: &Path, choice: Value) -> Request {
    let format = path.extension().unwrap().to_str().unwrap();
    let mut request = json!({
        "method": "export",
        "path": path.display().to_string(),
        "export_format": format,
    });
    for (key, value) in choice.as_object().unwrap() {
        request[key] = value.clone();
    }
    serde_json::from_value(request).unwrap()
}

/// The model with the lid's layer hidden.
fn window() -> (KetchupApp, LiveBridge, tempfile::TempDir) {
    let (mut app, mut bridge) = setup();
    bridge
        .execute(&mut app, super::program_access::apply_source(SOURCE), false)
        .unwrap_or_else(|code| panic!("{code}: {}", app.action_digest()));
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    let hide = Request::TagVisibility {
        expected: None,
        name: "cover".into(),
        visible: false,
    };
    bridge.execute(&mut app, hide, false).unwrap();
    crate::drawn_shape::tests::evaluate_exact(&mut app);
    (app, bridge, tempfile::tempdir().unwrap())
}

/// What an export must leave as it is: the document, its Undo steps and what is shown.
fn state(app: &KetchupApp) -> (String, u64, usize, Vec<(InstancePath, bool)>) {
    let snapshot = app.document.current();
    (
        snapshot.canonical_digest().to_string(),
        snapshot.revision_id(),
        app.undo_step_count(),
        snapshot
            .scene_query()
            .into_iter()
            .map(|part| (part.instance_path, part.visible))
            .collect(),
    )
}

/// The facets of an ASCII STL and the corners of the box around them.
fn stl(path: &Path) -> (usize, [f64; 3], [f64; 3]) {
    let text = std::fs::read_to_string(path).unwrap();
    let (mut low, mut high) = ([f64::MAX; 3], [f64::MIN; 3]);
    for line in text.lines() {
        if let Some(vertex) = line.trim().strip_prefix("vertex ") {
            for (axis, value) in vertex.split_whitespace().enumerate() {
                let value: f64 = value.parse().unwrap();
                low[axis] = low[axis].min(value);
                high[axis] = high[axis].max(value);
            }
        }
    }
    (text.matches("facet normal").count(), low, high)
}

#[test]
fn an_export_of_chosen_parts_writes_only_them_and_leaves_the_window_as_it_is() {
    let (mut app, mut bridge, directory) = window();
    let before = state(&app);
    let mut written = |name: &str, choice: Value| {
        let path = directory.path().join(name);
        let answer = bridge
            .execute(&mut app, export(&path, choice), false)
            .unwrap_or_else(|code| panic!("{code}: {}", app.action_digest()));
        assert_eq!(state(&app), before, "{name}");
        assert!(app.live.client_parts.is_none());
        (path, answer)
    };

    // The hidden lid, by its name.
    let (lid, answer) = written("lid.stl", json!({"parts": ["lid"]}));
    assert_eq!(stl(&lid), (12, [0.0, 0.0, 10.0], [40.0, 30.0, 15.0]));
    assert_eq!(answer["basis"], "chosen_parts", "{answer}");
    assert_eq!(answer["exported_parts"], json!(["lid"]), "{answer}");
    let report = std::fs::read_to_string(lid.with_extension("stl.loss.txt")).unwrap();
    assert!(report.contains("shown or hidden: lid\n"), "{report}");

    // A layer: the lid and both copies of the clip, not the base.
    let (print, answer) = written("print.stl", json!({"tags": ["print"]}));
    assert_eq!(stl(&print).0, 36);
    assert_eq!(answer["exported_part_count"], 3, "{answer}");
    assert_eq!(
        answer["exported_parts"],
        json!(["clip", "lid", "second/clip"]),
        "{answer}"
    );
    // Both together, and one copy of a component by the copy's name.
    let (both, _) = written(
        "both.stl",
        json!({"parts": ["base", "second"], "tags": ["cover"]}),
    );
    assert_eq!(stl(&both).0, 36);
    let (copy, answer) = written("copy.stl", json!({"parts": ["second"]}));
    assert_eq!(stl(&copy), (12, [200.0, 50.0, 0.0], [207.0, 56.0, 5.0]));
    assert_eq!(answer["exported_parts"], json!(["second/clip"]), "{answer}");

    // Without a choice, the visible parts as before.
    let (shown, answer) = written("shown.stl", json!({}));
    assert_eq!(stl(&shown), (36, [0.0; 3], [207.0, 80.0, 10.0]));
    assert_eq!(answer["basis"], "visible_parts", "{answer}");
    assert_eq!(answer.get("exported_parts"), None, "{answer}");
    let report = std::fs::read_to_string(shown.with_extension("stl.loss.txt")).unwrap();
    assert!(!report.contains("chosen_parts"), "{report}");
}

#[test]
fn every_format_of_bodies_writes_a_chosen_hidden_part() {
    let (mut app, mut bridge, directory) = window();
    let before = state(&app);
    for format in ["step", "iges", "3mf", "glb", "dae", "skp"] {
        let path = directory.path().join(format!("lid.{format}"));
        let answer = bridge
            .execute(&mut app, export(&path, json!({"parts": ["lid"]})), false)
            .unwrap_or_else(|code| panic!("{format} {code}: {}", app.action_digest()));
        assert_eq!(answer["exported_parts"], json!(["lid"]), "{format}");
        assert_eq!(state(&app), before, "{format}");
        let report = path.with_extension(format!("{format}.loss.txt"));
        let report = std::fs::read_to_string(report).unwrap();
        assert!(
            report.contains("shown or hidden: lid\n"),
            "{format}: {report}"
        );
        if format != "skp" {
            assert!(
                report.contains("occurrence_body_count=1\n")
                    || report.contains("occurrence_count=1\n"),
                "{format}: {report}"
            );
        }
        if matches!(format, "step" | "glb" | "dae") {
            let bytes = std::fs::read(&path).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            assert!(text.contains("lid") && !text.contains("clip"), "{format}");
            // The edge lines of a Viewer scene, which our own GLB import refuses.
            assert!(!text.contains("\"mode\":1"), "{format}");
        }
    }
}

/// A client's STEP file is made on a thread; the choice goes with it and is gone from
/// the window before the user can export anything there.
#[test]
fn a_step_export_that_runs_as_a_job_keeps_the_choice() {
    let (mut app, mut bridge, directory) = window();
    let path = directory.path().join("lid.step");
    let context = egui::Context::default();
    let (reply, answers) = mpsc::sync_channel(1);
    let queued = QueuedReply {
        id: 1,
        reply,
        cancelled: Arc::new(AtomicBool::new(false)),
    };
    let request = export(&path, json!({"parts": ["lid"]}));
    bridge.start_exchange_export(&mut app, &context, queued, request, false);
    assert!(matches!(
        bridge.program_check_job,
        Some(ProgramCheckJob::ExchangeExport(_))
    ));
    assert!(app.live.client_parts.is_none());
    let deadline = Instant::now() + Duration::from_secs(60);
    let answer = loop {
        if let Ok(answer) = answers.try_recv() {
            break answer;
        }
        assert!(Instant::now() < deadline, "the export did not finish");
        bridge.poll_program_check_job(&mut app, &context);
        std::thread::sleep(Duration::from_millis(1));
    };
    assert!(answer.ok, "{answer:?}");
    assert_eq!(answer.result.unwrap()["exported_parts"], json!(["lid"]));
    let report = std::fs::read_to_string(path.with_extension("step.loss.txt")).unwrap();
    assert!(report.contains("shown or hidden: lid\n"), "{report}");
    assert!(report.contains("occurrence_body_count=1\n"), "{report}");
}

#[test]
fn a_choice_that_names_nothing_is_refused_with_its_name_and_writes_nothing() {
    let (mut app, mut bridge, directory) = window();
    let before = state(&app);
    let mut refused = |name: &str, choice: Value, code: &str, said: &[&str]| {
        let path = directory.path().join(name);
        assert_eq!(
            bridge.execute(&mut app, export(&path, choice), false).err(),
            Some(code),
            "{name}"
        );
        let details = take_error_details().unwrap_or_default().to_string();
        for said in said {
            assert!(details.contains(said), "{said:?} missing: {details}");
        }
        assert!(
            !details.contains("\"lid\""),
            "a known part is not blamed: {details}"
        );
        assert!(!path.exists());
        assert_eq!(state(&app), before);
    };
    let unknown = json!({"parts": ["lid", "lidd"], "tags": ["prnt", "print"]});
    refused("a.stl", unknown, "entity_not_found", &["lidd", "prnt"]);
    refused(
        "b.stl",
        json!({"parts": []}),
        "invalid_params",
        &["at least one"],
    );
    // A format that writes more than the bodies of parts.
    let mut plan = json!({"parts": ["lid"]});
    plan["export_format"] = json!("dxf");
    refused("c.dxf", plan, "invalid_params", &["stl", "dxf"]);
}
