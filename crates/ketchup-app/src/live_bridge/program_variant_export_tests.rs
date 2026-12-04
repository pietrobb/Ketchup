//! #2477 step 3: every variant's cut list and takeoff, written to new files
//! from a worker thread while the window's document stays as it is.
use super::super::tests::setup;
use super::*;

const CABINET: &str = "W = param(\"width\", 600)\nH = param(\"height\", 720)\n\
box(\"left\", (18, 400, H), material = \"oak\")\n\
box(\"right\", (18, 400, H), at = (W - 18, 0, 0), material = \"oak\")\n\
box(\"top\", (W - 36, 400, 18), at = (18, 0, H - 18), material = \"oak\")\n";

fn run(bridge: &mut LiveBridge, app: &mut KetchupApp, request: Request) -> Value {
    bridge
        .execute(app, request, false)
        .unwrap_or_else(|code| panic!("{code}: {:?}", take_error_details()))
}

/// The cabinet with variants 600 (600 × 720) and 1000 (1000 × 900), left at 800 × 720.
fn cabinet_with_variants() -> (KetchupApp, LiveBridge) {
    let (mut app, mut bridge) = setup();
    let apply = Request::ApplyProgram {
        source_folder: None,
        expected: None,
        source: CABINET.to_owned(),
        overrides: None,
        file_name: Some("cabinet.star".into()),
        replace_document: true,
    };
    run(&mut bridge, &mut app, apply);
    for (name, width, height) in [("600", 600., 720.), ("1000", 1000., 900.), ("", 800., 720.)] {
        let params = BTreeMap::from([("width".to_owned(), width), ("height".to_owned(), height)]);
        let expected = app.live_bridge_stamp();
        run(
            &mut bridge,
            &mut app,
            Request::SetProgramParams { expected, params },
        );
        if !name.is_empty() {
            let (expected, name) = (app.live_bridge_stamp(), name.to_owned());
            run(
                &mut bridge,
                &mut app,
                Request::SaveProgramVariant { expected, name },
            );
        }
    }
    (app, bridge)
}

fn export(app: &KetchupApp, path: &Path) -> Request {
    Request::ExportProgramVariants {
        expected: app.live_bridge_stamp(),
        path: path.display().to_string(),
        decimal: CsvDecimal::Point,
        replace: false,
    }
}

/// [`export`] asking the user to replace a file there.
fn export_replacing(app: &KetchupApp, path: &Path) -> Request {
    let mut request = export(app, path);
    if let Request::ExportProgramVariants { replace, .. } = &mut request {
        *replace = true;
    }
    request
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap()
        .replace('\u{feff}', "")
}

#[test]
fn every_variant_is_exported_from_a_worker_and_the_document_stays_as_it_is() {
    let (mut app, mut bridge) = cabinet_with_variants();
    let folder = tempfile::tempdir().unwrap();
    let target = folder.path().join("cabinet.csv");
    let (stamp, undo) = (app.live_bridge_stamp(), app.undo_step_count());
    let program = app.document.current_rule_program().cloned();

    let context = egui::Context::default();
    let (reply, response) = mpsc::sync_channel(1);
    let queued = QueuedReply {
        id: 1,
        reply,
        cancelled: Arc::new(AtomicBool::new(false)),
    };
    let request = export(&app, &target);
    bridge.start_queued_variant_export(&mut app, &context, queued, request);
    // The UI thread only started the job; the worker evaluates and writes.
    assert!(bridge.program_check_job.is_some());
    let deadline = Instant::now() + Duration::from_secs(60);
    let answer = loop {
        bridge.poll_program_check_job(&mut app, &context);
        if let Ok(answer) = response.try_recv() {
            break answer;
        }
        assert!(Instant::now() < deadline, "the export did not finish");
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    assert!(answer.ok, "{answer:?}");
    let result = answer.result.unwrap();
    assert_eq!(result["exported"], 2, "{result}");
    assert_eq!(result["failed"], 0, "{result}");
    assert_eq!(result["variants"][0]["name"], "1000", "{result}");
    assert_eq!(result["variants"][0]["params"]["height"], 900.0, "{result}");
    assert_eq!(result["variants"][1]["parts"], 3, "{result}");

    // Height and the top's length follow each variant, not the window's 800 × 720.
    // The test window speaks English: decimal point, columns split on commas.
    let cut_list = read(&target);
    let lines = cut_list.lines().collect::<Vec<_>>();
    assert_eq!(
        lines,
        [
            "variant,position,parts,material,length_mm,width_mm,thickness_mm,count",
            "1000,1,top,oak,964,400,18,1",
            "1000,2,\"left, right\",oak,900,400,18,2",
            "600,1,\"left, right\",oak,720,400,18,2",
            "600,2,top,oak,564,400,18,1",
        ],
        "{cut_list}"
    );
    let takeoff = read(&folder.path().join("cabinet.takeoff.csv"));
    assert!(
        takeoff.starts_with("variant,category,material,width_mm,thickness_mm,count,"),
        "{takeoff}"
    );
    let totals = takeoff
        .lines()
        .filter(|line| line.contains(",TOTAL,oak,"))
        .map(|line| line.split(',').next().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(totals, ["1000", "600"], "{takeoff}");

    assert_eq!(
        app.live_bridge_stamp(),
        stamp,
        "the export publishes nothing"
    );
    assert_eq!(app.undo_step_count(), undo);
    assert_eq!(app.document.current_rule_program().cloned(), program);
}

/// UI-9 (review 2026-10-17): a client names how CSV numbers are written
/// (`decimal`), a point unless it asks; the window's language plays no part.
#[test]
fn a_variant_export_writes_numbers_as_the_request_names_them() {
    let (mut app, mut bridge) = cabinet_with_variants();
    app.set_ui_language(crate::language::UiLanguage::Slovak);
    let folder = tempfile::tempdir().unwrap();
    for (decimal, name, header) in [
        (None, "plain.csv", "variant,position,"),
        (Some("comma"), "comma.csv", "variant;position;"),
        (Some("point"), "point.csv", "variant,position,"),
    ] {
        let path = folder.path().join(name);
        let mut request = json!({
            "method": "export_program_variants",
            "expected": app.live_bridge_stamp(),
            "path": path,
        });
        if let Some(decimal) = decimal {
            request["decimal"] = json!(decimal);
        }
        let request: Request = serde_json::from_value(request).unwrap();
        run(&mut bridge, &mut app, request);
        let cut_list = read(&path);
        assert!(cut_list.starts_with(header), "{decimal:?}\n{cut_list}");
    }
}

/// Owner decision R1.2 (review 2026-11-19 og): a file there is replaced only with
/// replace and once the user agrees in the window, as every export asks.
/// Vratimov VRAT-8c: asked while the request waited, a user away from the window
/// held it until the client got response_timeout after 15 minutes; the request
/// is answered at once that the window asks, and the window asks after.
#[test]
fn an_export_replaces_a_file_once_the_user_agrees_and_needs_variants() {
    let (app, mut bridge) = cabinet_with_variants();
    let declining = crate::dialogs::ScriptedFileDialogs::new();
    let asked = declining.clone();
    let mut app = app.with_dialogs(Box::new(declining));
    let folder = tempfile::tempdir().unwrap();
    let takeoff = folder.path().join("cabinet.takeoff.xlsx");
    std::fs::write(&takeoff, b"user file").unwrap();
    let target = folder.path().join("cabinet.xlsx");
    let request = export(&app, &target);
    assert_eq!(
        bridge.execute(&mut app, request, false),
        Err("export_target_exists")
    );
    let reason = take_error_details().unwrap().to_string();
    assert!(reason.contains("replace: true"), "{reason}");
    let request = export_replacing(&app, &target);
    assert_eq!(
        bridge.execute(&mut app, request, false),
        Err("awaiting_user_confirmation")
    );
    let answer = take_error_details().unwrap().to_string();
    for said in [
        "cabinet.takeoff.xlsx",
        "asks the user",
        "\"asked_in_window\":true",
    ] {
        assert!(answer.contains(said), "{said:?} missing: {answer}");
    }
    assert!(
        asked.high_risk_prompts().is_empty(),
        "not asked while the request waits"
    );
    app.ask_client_replace();
    assert_eq!(asked.high_risk_prompts().len(), 1);
    let request = export_replacing(&app, &target);
    assert_eq!(
        bridge.execute(&mut app, request, false),
        Err("export_replace_declined")
    );
    assert_eq!(std::fs::read(&takeoff).unwrap(), b"user file");
    assert!(!target.exists(), "neither table is written");

    let agreeing = crate::dialogs::ScriptedFileDialogs::new().always_confirm_high_risk_as(7);
    let probe = agreeing.clone();
    let mut app = app.with_dialogs(Box::new(agreeing));
    let request = export_replacing(&app, &target);
    assert_eq!(
        bridge.execute(&mut app, request, false),
        Err("awaiting_user_confirmation")
    );
    app.ask_client_replace();
    let request = export_replacing(&app, &target);
    let result = run(&mut bridge, &mut app, request);
    assert_eq!(result["exported"], 2, "{result}");
    assert_eq!(
        probe.high_risk_prompts().len(),
        1,
        "only the file there is asked about"
    );
    assert!(
        std::fs::read(&takeoff).unwrap().starts_with(b"PK"),
        "replaced"
    );
    assert!(
        std::fs::read(&target).unwrap().starts_with(b"PK"),
        "written new"
    );

    for path in [
        folder.path().join("cabinet.pdf"),
        PathBuf::from("cabinet.csv"),
    ] {
        let request = export(&app, &path);
        assert_eq!(
            bridge.execute(&mut app, request, false),
            Err("invalid_path")
        );
    }

    let written = folder.path().join("both.xlsx");
    let request = export(&app, &written);
    let result = run(&mut bridge, &mut app, request);
    assert_eq!(result["exported"], 2, "{result}");
    assert!(
        std::fs::read(&written).unwrap().starts_with(b"PK"),
        "an XLSX workbook"
    );
    assert!(folder.path().join("both.takeoff.xlsx").exists());

    for name in ["1000", "600"] {
        let (expected, name) = (app.live_bridge_stamp(), name.to_owned());
        run(
            &mut bridge,
            &mut app,
            Request::DeleteProgramVariant { expected, name },
        );
    }
    let request = export(&app, &folder.path().join("none.csv"));
    assert_eq!(
        bridge.execute(&mut app, request, false),
        Err("invalid_params")
    );
    let reason = take_error_details().unwrap().to_string();
    assert!(reason.contains("save_variant"), "{reason}");
}

/// Review 2026-11-27 R1127-OW-1: the user's agreement for one table was taken
/// by a request that then waited on the other's question and wrote nothing, so
/// with the cut list changed after the user agreed, each request asked about
/// one table and spent the other's agreement, for ever.
#[test]
fn an_agreement_holds_while_the_other_file_is_asked_about_again() {
    let (app, mut bridge) = cabinet_with_variants();
    let agreeing = crate::dialogs::ScriptedFileDialogs::new().always_confirm_high_risk_as(7);
    let probe = agreeing.clone();
    let mut app = app.with_dialogs(Box::new(agreeing));
    let folder = tempfile::tempdir().unwrap();
    let target = folder.path().join("cabinet.xlsx");
    let takeoff = folder.path().join("cabinet.takeoff.xlsx");
    std::fs::write(&target, b"user cut list").unwrap();
    std::fs::write(&takeoff, b"user takeoff").unwrap();
    let request = export_replacing(&app, &target);
    assert_eq!(
        bridge.execute(&mut app, request, false),
        Err("awaiting_user_confirmation")
    );
    app.ask_client_replace();
    assert_eq!(
        probe.high_risk_prompts().len(),
        2,
        "both tables are asked about"
    );
    std::fs::write(&target, b"user cut list, changed").unwrap();
    let request = export_replacing(&app, &target);
    assert_eq!(
        bridge.execute(&mut app, request, false),
        Err("awaiting_user_confirmation"),
        "the changed cut list is asked about again"
    );
    app.ask_client_replace();
    assert_eq!(
        probe.high_risk_prompts().len(),
        3,
        "the takeoff is not asked again"
    );
    let request = export_replacing(&app, &target);
    let result = run(&mut bridge, &mut app, request);
    assert_eq!(result["exported"], 2, "{result}");
    assert!(std::fs::read(&target).unwrap().starts_with(b"PK"));
    assert!(std::fs::read(&takeoff).unwrap().starts_with(b"PK"));
}

/// Review R1202ac §4: with one table still to be asked about and the other
/// declined, the request was refused, yet the window asked the user about the
/// first table all the same, for an export that writes nothing.
#[test]
fn a_request_refused_for_one_table_leaves_no_question_about_the_other() {
    let (app, mut bridge) = cabinet_with_variants();
    let declining = crate::dialogs::ScriptedFileDialogs::new();
    let asked = declining.clone();
    let mut app = app.with_dialogs(Box::new(declining));
    let folder = tempfile::tempdir().unwrap();
    let target = folder.path().join("cabinet.xlsx");
    let takeoff = folder.path().join("cabinet.takeoff.xlsx");
    std::fs::write(&takeoff, b"user takeoff").unwrap();
    let request = export_replacing(&app, &target);
    assert_eq!(
        bridge.execute(&mut app, request, false),
        Err("awaiting_user_confirmation")
    );
    app.ask_client_replace();
    assert_eq!(
        asked.high_risk_prompts().len(),
        1,
        "the takeoff is declined"
    );
    std::fs::write(&target, b"user cut list").unwrap();
    let request = export_replacing(&app, &target);
    assert_eq!(
        bridge.execute(&mut app, request, false),
        Err("export_replace_declined")
    );
    app.ask_client_replace();
    assert_eq!(
        asked.high_risk_prompts().len(),
        1,
        "the cut list of a refused export is not asked about"
    );
    assert_eq!(std::fs::read(&target).unwrap(), b"user cut list");
}
