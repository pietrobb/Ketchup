//! `file action=import` of a `.dwg` drawing: it imports as the profiles of its
//! DXF conversion in one Undo step, the review names the DWG version and what
//! the DWG reader left out, and a file that is no DWG or is too large is
//! refused without changing the document.

use super::*;
use crate::app::dwg_import::{LAYERED_DRAWING_DXF, read_dwg};
use crate::live_bridge::program_check::ProgramCheckJob;
use crate::live_bridge::program_dry_run::QueuedReply;
use ketchup_model::import::ImportFormat;
use ketchup_program::CancelToken;

fn layered_dwg(directory: &Path, name: &str) -> PathBuf {
    let path = directory.join(name);
    std::fs::write(
        &path,
        ketchup_dwg::dxf_to_dwg(LAYERED_DRAWING_DXF.as_bytes()).unwrap(),
    )
    .unwrap();
    path
}

fn importing_dwg(bridge: &LiveBridge) -> bool {
    matches!(
        bridge.program_check_job,
        Some(ProgramCheckJob::DwgImport(_))
    )
}

fn import(path: &Path) -> Request {
    Request::Import {
        expected: None,
        path: path.display().to_string(),
        unit: None,
        as_underlay: false,
        revision_of: None,
        code_page: None,
    }
}

fn import_underlay(path: &Path) -> Request {
    Request::Import {
        expected: None,
        path: path.display().to_string(),
        unit: None,
        as_underlay: true,
        revision_of: None,
        code_page: None,
    }
}

fn export_profiles(path: &Path) -> Request {
    Request::Export(crate::live_bridge::interchange::ExportRequest {
        expected: None,
        path: path.display().to_string(),
        export_format: "dxf".to_owned(),
        drawing_scale: None,
        image: None,
        cam_dialect: None,
        cam_operations: None,
        parts: None,
        tags: None,
        overwrite: false,
    })
}

#[test]
fn a_dwg_drawing_imports_as_the_profiles_of_its_dxf_in_one_undo_step() {
    let directory = tempfile::tempdir().unwrap();
    let (dxf, dwg) = (
        directory.path().join("plan.dxf"),
        directory.path().join("plan.dwg"),
    );
    std::fs::write(&dxf, LAYERED_DRAWING_DXF).unwrap();
    std::fs::write(
        &dwg,
        ketchup_dwg::dxf_to_dwg(LAYERED_DRAWING_DXF.as_bytes()).unwrap(),
    )
    .unwrap();

    let mut imported = Vec::new();
    for (index, source) in [&dxf, &dwg].into_iter().enumerate() {
        let (mut app, mut bridge) = setup();
        let undo = app.undo_step_count();
        let answer = bridge
            .execute(&mut app, import(source), false)
            .unwrap_or_else(|code| panic!("{code}: {}", app.action_digest()));
        assert_eq!(answer["imported"], true, "{answer}");
        assert_eq!(app.undo_step_count(), undo + 1, "one Undo step");
        let profiles = directory.path().join(format!("profiles-{index}.dxf"));
        bridge
            .execute(&mut app, export_profiles(&profiles), false)
            .unwrap_or_else(|code| panic!("{code}: {}", app.action_digest()));
        imported.push((answer["review"].clone(), std::fs::read(&profiles).unwrap()));
    }
    let [(from_dxf, dxf_profiles), (from_dwg, dwg_profiles)] = imported.as_slice() else {
        unreachable!()
    };

    assert_eq!(from_dxf["dwg"], Value::Null);
    assert_eq!(
        from_dwg["dwg"],
        json!({"version": ketchup_dwg::WRITTEN_VERSION, "skipped_records": []})
    );
    for field in [
        "profiles",
        "layers",
        "layers_total",
        "unit",
        "unit_from_file",
    ] {
        assert_eq!(from_dwg[field], from_dxf[field], "{field}");
    }
    assert_eq!(from_dwg["profiles"], 3);
    assert_eq!(from_dwg["layers"], json!(["cut", "holes", "outline"]));
    assert_eq!(from_dwg["unit"], "mm");
    assert_eq!(from_dwg["unit_from_file"], true);
    assert_eq!(
        dwg_profiles, dxf_profiles,
        "the same profiles, written out again"
    );
}

#[test]
fn a_file_that_is_no_dwg_is_refused_and_changes_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let garbage = directory.path().join("garbage.dwg");
    std::fs::write(&garbage, b"AC1032 but no drawing follows").unwrap();
    let (mut app, mut bridge) = setup();
    let (digest, undo) = (app.canonical_digest(), app.undo_step_count());

    assert_eq!(
        bridge.execute(&mut app, import(&garbage), false),
        Err("import_failed")
    );
    let error = app
        .import_file(ImportFormat::Dxf, &garbage, None)
        .unwrap_err()
        .to_string();
    assert!(error.contains("DWG file"), "{error}");
    assert_eq!(app.canonical_digest(), digest);
    assert_eq!(app.undo_step_count(), undo);
}

/// Review SEC-5: a DWG file whose section map declares 300 GiB. Read in the
/// window's process the reader would abort it on the allocation; the size is
/// refused with its cause first (2026-11-26 ac), and the next file imports.
#[test]
fn a_dwg_declaring_a_huge_section_is_refused_and_the_window_lives_on() {
    let directory = tempfile::tempdir().unwrap();
    let dwg = ketchup_dwg::dxf_to_dwg(LAYERED_DRAWING_DXF.as_bytes()).unwrap();
    let (hostile, plan) = (
        directory.path().join("hostile.dwg"),
        directory.path().join("plan.dwg"),
    );
    std::fs::write(
        &hostile,
        ketchup_dwg::testing::with_declared_header_section(&dwg, 300 << 30),
    )
    .unwrap();
    std::fs::write(&plan, &dwg).unwrap();
    let (mut app, mut bridge) = setup();
    let (digest, undo) = (app.canonical_digest(), app.undo_step_count());

    assert_eq!(
        bridge.execute(&mut app, import(&hostile), false),
        Err("import_failed")
    );
    let error = app
        .import_file(ImportFormat::Dxf, &hostile, None)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("declares its AcDb:Header section"),
        "{error}"
    );
    assert_eq!(app.canonical_digest(), digest);
    assert_eq!(app.undo_step_count(), undo);

    let answer = bridge
        .execute(&mut app, import(&plan), false)
        .unwrap_or_else(|code| panic!("{code}: {}", app.action_digest()));
    assert_eq!(answer["review"]["profiles"], 3, "{answer}");
    assert_eq!(app.undo_step_count(), undo + 1);
}

/// Review DR-3: a client's DWG import does not read the file on the window's
/// thread. The poll that takes the request only starts a job and returns; the
/// window keeps polling, names the import as busy, and imports in a later poll.
#[test]
fn a_clients_dwg_import_reads_the_file_off_the_windows_thread() {
    let directory = tempfile::tempdir().unwrap();
    let dwg = layered_dwg(directory.path(), "plan.dwg");
    let mut wire = Wire::new();
    wire.call(Request::Status {});
    let undo = wire.app.undo_step_count();

    wire.send(import(&dwg), false);
    let mut reader = wire.stream.try_clone().unwrap();
    let (sender, answers) = mpsc::channel();
    let reading = std::thread::spawn(move || {
        let mut header = [0; 4];
        reader.read_exact(&mut header).unwrap();
        let mut bytes = vec![0; u32::from_be_bytes(header) as usize];
        reader.read_exact(&mut bytes).unwrap();
        sender
            .send(serde_json::from_slice::<Response>(&bytes).unwrap())
            .unwrap();
    });
    let deadline = Instant::now() + Duration::from_secs(60);
    while !importing_dwg(wire.app.live.bridge.as_ref().unwrap()) {
        assert!(
            Instant::now() < deadline,
            "the import was never a job: the window read the file itself"
        );
        assert!(answers.try_recv().is_err(), "answered without a job");
        wire.app.poll_live_bridge(&wire.context);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let bridge = wire.app.live.bridge.as_ref().unwrap();
    let busy = serde_json::to_value(bridge.busy_jobs()).unwrap();
    assert_eq!(busy[0]["target"], "import", "{busy}");
    assert_eq!(wire.app.undo_step_count(), undo, "nothing imported yet");

    let answer = loop {
        if let Ok(answer) = answers.try_recv() {
            break answer;
        }
        assert!(Instant::now() < deadline, "the import did not finish");
        wire.app.poll_live_bridge(&wire.context);
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    reading.join().unwrap();
    assert!(answer.ok, "{answer:?}");
    let result = answer.result.unwrap();
    assert_eq!(result["review"]["profiles"], 3, "{result}");
    assert_eq!(
        result["review"]["dwg"]["version"],
        ketchup_dwg::WRITTEN_VERSION
    );
    assert_eq!(wire.app.undo_step_count(), undo + 1, "one Undo step");
}

/// A cancelled DWG import is answered at once, stops its worker and changes
/// nothing.
#[test]
fn a_cancelled_dwg_import_changes_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let dwg = layered_dwg(directory.path(), "plan.dwg");
    let (mut app, mut bridge) = setup();
    let (digest, undo) = (app.canonical_digest(), app.undo_step_count());
    let context = egui::Context::default();
    let (reply, answers) = mpsc::sync_channel(1);
    let cancelled = Arc::new(AtomicBool::new(false));
    let queued = QueuedReply {
        id: 1,
        reply,
        cancelled: Arc::clone(&cancelled),
    };

    bridge.start_dwg_import(&mut app, &context, queued, import(&dwg), false);
    assert!(importing_dwg(&bridge));
    cancelled.store(true, Ordering::Release);
    bridge.poll_program_check_job(&mut app, &context);

    let answer = answers.try_recv().expect("answered in the same poll");
    assert_eq!(answer.error.as_deref(), Some("request_cancelled"));
    assert!(bridge.program_check_job.is_none());
    assert_eq!(app.canonical_digest(), digest);
    assert_eq!(app.undo_step_count(), undo);
}

/// Review 2026-11-02 MCP-122: an import without `expected` landed in the
/// document the user started while the file was read.
#[test]
fn an_import_started_before_new_does_not_land_in_the_new_document() {
    let directory = tempfile::tempdir().unwrap();
    let dwg = layered_dwg(directory.path(), "plan.dwg");
    let (mut app, mut bridge) = setup();
    let context = egui::Context::default();
    let (reply, answers) = mpsc::sync_channel(1);
    let queued = QueuedReply {
        id: 1,
        reply,
        cancelled: Arc::new(AtomicBool::new(false)),
    };
    bridge.start_dwg_import(&mut app, &context, queued, import(&dwg), false);
    assert!(importing_dwg(&bridge));
    app.live.bridge = Some(bridge);
    app.new_document();
    let mut bridge = app.live.bridge.take().unwrap();
    let (digest, undo) = (app.canonical_digest(), app.undo_step_count());

    let deadline = Instant::now() + Duration::from_secs(60);
    let answer = loop {
        bridge.poll_program_check_job(&mut app, &context);
        if let Ok(answer) = answers.recv_timeout(Duration::from_millis(5)) {
            break answer;
        }
        assert!(Instant::now() < deadline, "the import did not finish");
    };
    assert_eq!(
        answer.error.as_deref(),
        Some("stale_document"),
        "{answer:?}"
    );
    assert!(bridge.program_check_job.is_none());
    assert_eq!(app.canonical_digest(), digest);
    assert_eq!(app.undo_step_count(), undo);
}

/// Review 2026-11-02 MCP-123: the reading thread was "ketchup-dwg-import"
/// for a STEP or IGES file and an underlay too.
#[test]
fn the_import_thread_and_busy_reason_name_what_is_read() {
    use crate::ImportKind;
    use crate::live_bridge::dwg_import::import_job_names;
    use ketchup_model::underlay::raster::RasterFormat;
    assert_eq!(
        import_job_names(ImportFormat::Step.into(), false).0,
        "ketchup-step-import"
    );
    assert_eq!(
        import_job_names(ImportFormat::Iges.into(), false).0,
        "ketchup-iges-import"
    );
    assert_eq!(
        import_job_names(ImportFormat::Dxf.into(), true).0,
        "ketchup-underlay-import"
    );
    assert_eq!(
        import_job_names(ImportFormat::Dxf.into(), false).0,
        "ketchup-dwg-import"
    );
    let image = ImportKind::Image(RasterFormat::Png);
    assert_eq!(
        import_job_names(image, true),
        (
            "ketchup-image-underlay-import",
            "An image is being read as an underlay."
        )
    );
    for (format, underlay) in [
        (ImportFormat::Step.into(), false),
        (ImportFormat::Iges.into(), false),
        (ImportFormat::Dxf.into(), true),
        (image, true),
    ] {
        assert!(!import_job_names(format, underlay).1.contains("DWG"));
    }
}

fn step_box() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpora/r0/step/self-authored-box.step")
}

fn with_exact_worker(mut app: KetchupApp) -> KetchupApp {
    let worker = ketchup_application::evaluation::exact_worker_candidates()
        .into_iter()
        .find(|path| path.is_file())
        .expect("build ketchup-exact-worker before this test");
    app.connect_exact_worker(worker).unwrap();
    app
}

/// Review 2026-11-01 MCP-100: a client's STEP import has the exact worker read the file
/// off the window's thread, as a DWG import does; before, the window waited for the
/// worker's XDE inspection, up to its whole budget, and could not cancel it.
#[test]
fn a_clients_step_import_reads_the_file_off_the_windows_thread() {
    let mut app = KetchupApp::new();
    app.selection.clear();
    let mut wire = Wire::connect(with_exact_worker(app));
    wire.call(Request::Status {});
    let undo = wire.app.undo_step_count();

    wire.send(import(&step_box()), false);
    let mut reader = wire.stream.try_clone().unwrap();
    reader
        .set_read_timeout(Some(Duration::from_secs(60)))
        .unwrap();
    let (sender, answers) = mpsc::channel();
    let reading = std::thread::spawn(move || {
        let mut header = [0; 4];
        reader.read_exact(&mut header).unwrap();
        let mut bytes = vec![0; u32::from_be_bytes(header) as usize];
        reader.read_exact(&mut bytes).unwrap();
        sender
            .send(serde_json::from_slice::<Response>(&bytes).unwrap())
            .unwrap();
    });
    let deadline = Instant::now() + Duration::from_secs(60);
    while !importing_dwg(wire.app.live.bridge.as_ref().unwrap()) {
        assert!(
            Instant::now() < deadline,
            "the import was never a job: the window read the file itself"
        );
        wire.app.poll_live_bridge(&wire.context);
        assert!(
            answers.recv_timeout(Duration::from_millis(1)).is_err(),
            "answered without a job"
        );
    }
    let bridge = wire.app.live.bridge.as_ref().unwrap();
    let busy = serde_json::to_value(bridge.busy_jobs()).unwrap();
    assert_eq!(busy[0]["target"], "import", "{busy}");
    assert_eq!(wire.app.undo_step_count(), undo, "nothing imported yet");

    let answer = loop {
        assert!(Instant::now() < deadline, "the import did not finish");
        wire.app.poll_live_bridge(&wire.context);
        if let Ok(answer) = answers.recv_timeout(Duration::from_millis(1)) {
            break answer;
        }
    };
    reading.join().unwrap();
    assert!(answer.ok, "{answer:?}");
    let result = answer.result.unwrap();
    assert_eq!(result["review"]["solids"], 1, "{result}");
    assert_eq!(result["review"]["complete"], true, "{result}");
    assert_eq!(wire.app.undo_step_count(), undo + 1, "one Undo step");
}

/// MCP-100: a cancelled STEP import is answered at once and changes nothing; the same
/// job not cancelled imports the file in one Undo step.
#[test]
fn a_cancelled_step_import_changes_nothing_and_an_uncancelled_one_imports() {
    let (app, mut bridge) = setup();
    let mut app = with_exact_worker(app);
    let (digest, undo) = (app.canonical_digest(), app.undo_step_count());
    let context = egui::Context::default();
    let start = |bridge: &mut LiveBridge, app: &mut KetchupApp| {
        let (reply, answers) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let queued = QueuedReply {
            id: 1,
            reply,
            cancelled: Arc::clone(&cancelled),
        };
        bridge.start_dwg_import(app, &context, queued, import(&step_box()), false);
        assert!(importing_dwg(bridge));
        (answers, cancelled)
    };

    let (answers, cancelled) = start(&mut bridge, &mut app);
    cancelled.store(true, Ordering::Release);
    bridge.poll_program_check_job(&mut app, &context);
    let answer = answers.try_recv().expect("answered in the same poll");
    assert_eq!(answer.error.as_deref(), Some("request_cancelled"));
    assert!(bridge.program_check_job.is_none());
    assert_eq!(app.canonical_digest(), digest);
    assert_eq!(app.undo_step_count(), undo);

    let (answers, _cancelled) = start(&mut bridge, &mut app);
    // Review 2026-11-02 MCP-123: it said "DWG import" for a STEP file too.
    let busy = serde_json::to_value(bridge.busy_jobs()).unwrap();
    assert_eq!(busy[0]["target"], "import", "{busy}");
    assert_eq!(
        busy[0]["reason"], "A STEP file is being imported.",
        "{busy}"
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    let answer = loop {
        bridge.poll_program_check_job(&mut app, &context);
        if let Ok(answer) = answers.recv_timeout(Duration::from_millis(5)) {
            break answer;
        }
        assert!(Instant::now() < deadline, "the import did not finish");
    };
    assert!(answer.ok, "{answer:?}");
    assert_eq!(answer.result.unwrap()["review"]["solids"], 1);
    assert_eq!(app.undo_step_count(), undo + 1, "one Undo step");
}

/// A conversion an open review or an import still holds is never dropped from
/// the cache, so publishing it does not read the file again on the window's
/// thread, however many other DWG files were read meanwhile.
#[test]
fn a_held_dwg_conversion_is_not_read_again() {
    let drawing = |radius: &str| {
        let dxf = LAYERED_DRAWING_DXF.replace("40\n7.5\n", &format!("40\n{radius}\n"));
        ketchup_dwg::dxf_to_dwg(dxf.as_bytes()).unwrap()
    };
    let cancel = CancelToken::default();
    let reviewed = drawing("7.25");
    let held = read_dwg(&reviewed, &cancel).unwrap();
    for radius in ["7.125", "7.0625", "7.03125"] {
        read_dwg(&drawing(radius), &cancel).unwrap();
    }

    let again = read_dwg(&reviewed, &cancel).unwrap();
    assert!(Arc::ptr_eq(&held, &again), "read again in the worker");
}

/// `file action=import as_underlay=true`: a DWG drawing is kept as an underlay in one Undo
/// step and adds no part; the summary names its tags, `tag_visibility` hides one layer and
/// `remove_underlay` takes it out again in one more step.
#[test]
fn a_dwg_drawing_imports_as_an_underlay_shown_by_its_tags_and_is_removed_again() {
    let directory = tempfile::tempdir().unwrap();
    let dwg = layered_dwg(directory.path(), "plan.dwg");
    let (mut app, mut bridge) = setup();
    let (undo, occurrences) = (
        app.undo_step_count(),
        app.document.current().occurrences().count(),
    );

    let answer = bridge
        .execute(&mut app, import_underlay(&dwg), false)
        .unwrap_or_else(|code| panic!("{code}: {}", app.action_digest()));

    assert_eq!(answer["imported"], true, "{answer}");
    // In the order the drawing first draws on them.
    assert_eq!(
        answer["underlay"]["layers"],
        json!(["outline", "cut", "holes"])
    );
    assert_eq!(
        answer["underlay"]["dwg_version"],
        ketchup_dwg::WRITTEN_VERSION
    );
    assert_eq!(app.undo_step_count(), undo + 1, "one Undo step");
    assert_eq!(app.document.current().occurrences().count(), occurrences);
    let summary = bridge
        .execute(&mut app, Request::Summary {}, false)
        .unwrap();
    let underlay = &summary["underlays"][0];
    assert_eq!(underlay["id"], answer["underlay_id"], "{summary}");
    let layer_tag = underlay["layers"][0]["tag"]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("{summary}"))
        .to_owned();
    let hide = Request::TagVisibility {
        expected: None,
        name: layer_tag.clone(),
        visible: false,
    };
    bridge.execute(&mut app, hide, false).unwrap();
    assert!(app.underlay_draws()[0].visible.len() == 2);

    let remove = Request::RemoveUnderlay {
        expected: None,
        underlay_id: answer["underlay_id"].as_u64().unwrap(),
    };
    let removed = bridge.execute(&mut app, remove, false).unwrap();
    assert_eq!(removed["removed"], true);
    assert_eq!(app.undo_step_count(), undo + 3);
    assert_eq!(app.document.current().underlays().count(), 0);
    let summary = bridge
        .execute(&mut app, Request::Summary {}, false)
        .unwrap();
    assert!(
        !summary["tags"].to_string().contains(&layer_tag),
        "{summary}"
    );
}

#[test]
fn only_a_drawing_imports_as_an_underlay() {
    let directory = tempfile::tempdir().unwrap();
    let stl = directory.path().join("part.stl");
    std::fs::write(&stl, "solid empty\nendsolid empty\n").unwrap();
    let (mut app, mut bridge) = setup();
    let digest = app.canonical_digest();
    let code = bridge
        .execute(&mut app, import_underlay(&stl), false)
        .unwrap_err();
    assert_eq!(code, "invalid_params");
    assert_eq!(app.canonical_digest(), digest);
}

/// `inspect action=underlay_snap`: a drawing in S-JTSK metres, moved near the origin on
/// import, snaps at the end, middle and line of its line and where another crosses it,
/// names the point in the drawing's own coordinates, measures the line and between two
/// snaps; a hidden layer gives nothing.
#[test]
fn a_client_snaps_to_and_measures_an_underlay_line_in_its_drawing_coordinates() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("site.dxf");
    let site = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n",
        "0\nLINE\n8\nparcel\n10\n-500000\n20\n-1200000\n11\n-499990\n21\n-1200000\n",
        // Across it 4 m from its start.
        "0\nLINE\n8\nparcel\n10\n-499996\n20\n-1200001\n11\n-499996\n21\n-1199999\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    std::fs::write(&path, site).unwrap();
    let (mut app, mut bridge) = setup();
    let answer = bridge
        .execute(&mut app, import_underlay(&path), false)
        .unwrap_or_else(|code| panic!("{code}: {}", app.action_digest()));
    let offset: [f64; 2] = serde_json::from_value(answer["underlay"]["offset_mm"].clone()).unwrap();
    // Built on the job's thread that read the drawing: there without waiting.
    assert!(app.underlay_snaps_built());
    // After the move the 10 m line starts here.
    let start = [-500_000_000.0 - offset[0], -1_200_000_000.0 - offset[1]];
    let snap = |point_mm: [f64; 2], radius_mm: Option<f64>| Request::UnderlaySnap {
        expected: None,
        point_mm,
        to_mm: None,
        radius_mm,
        underlay_id: None,
    };
    let digest = app.canonical_digest();

    let near_middle = [start[0] + 5_000.0, start[1] + 3.0];
    let found = bridge
        .execute(&mut app, snap(near_middle, None), false)
        .unwrap();
    assert_eq!(
        found["midpoint"]["point_mm"],
        json!([start[0] + 5_000.0, start[1]]),
        "{found}"
    );
    assert_eq!(
        found["midpoint"]["drawing_mm"],
        json!([-499_995_000.0, -1_200_000_000.0])
    );
    assert_eq!(found["midpoint"]["layer"], "parcel");
    assert_eq!(found["snaps_ready"], true);
    assert_eq!(found["nearest"]["distance_mm"], 3.0);
    assert_eq!(found["endpoint"], Value::Null, "the ends are 5 m away");
    assert_eq!(found["line"]["length_mm"], 10_000.0);
    assert_eq!(found["line"]["start_mm"], json!(start));

    let found = bridge
        .execute(
            &mut app,
            snap([start[0] - 4.0, start[1] + 3.0], None),
            false,
        )
        .unwrap();
    assert_eq!(found["endpoint"]["point_mm"], json!(start));
    assert_eq!(found["endpoint"]["distance_mm"], 5.0);

    // From near the crossing to near the start: the crossing and the start, 4 m apart.
    let cross = [start[0] + 4_000.0, start[1]];
    let measured = bridge
        .execute(
            &mut app,
            Request::UnderlaySnap {
                expected: None,
                point_mm: [cross[0] + 2.0, cross[1] + 1.0],
                to_mm: Some([start[0] - 4.0, start[1] + 3.0]),
                radius_mm: None,
                underlay_id: None,
            },
            false,
        )
        .unwrap();
    assert_eq!(
        measured["intersection"]["point_mm"],
        json!(cross),
        "{measured}"
    );
    assert_eq!(
        measured["intersection"]["drawing_mm"],
        json!([-499_996_000.0, -1_200_000_000.0])
    );
    assert_eq!(measured["measure"]["from"]["snap"], "intersection");
    assert_eq!(measured["measure"]["to"]["snap"], "endpoint");
    assert_eq!(measured["measure"]["to"]["point_mm"], json!(start));
    assert_eq!(measured["measure"]["distance_mm"], 4_000.0);
    assert_eq!(app.canonical_digest(), digest, "a snap changes nothing");

    let far = bridge
        .execute(&mut app, snap(near_middle, Some(2.0)), false)
        .unwrap();
    assert_eq!(far["nearest"], Value::Null);
    assert_eq!(far["line"], Value::Null);
    let refused = bridge.execute(&mut app, snap(near_middle, Some(-1.0)), false);
    assert_eq!(refused.unwrap_err(), "invalid_params");
    let missing = Request::UnderlaySnap {
        expected: None,
        point_mm: near_middle,
        to_mm: None,
        radius_mm: None,
        underlay_id: Some(99),
    };
    assert_eq!(
        bridge.execute(&mut app, missing, false).unwrap_err(),
        "entity_not_found"
    );

    let underlay = app.document.current().underlays().next().unwrap().clone();
    assert!(app.set_tag_visibility(underlay.layers[0].tag, false));
    let hidden = bridge
        .execute(&mut app, snap(near_middle, None), false)
        .unwrap();
    assert_eq!(hidden["nearest"], Value::Null);
}

/// Review 2026-10-26 UL-41: a cadastral map and site plans at its edge, in one national grid
/// (S-JTSK) 1.5 and 6 km from the map's middle, lie on each other: each plan's line is where
/// the map's coordinates put it, not left at the plan's own middle.
#[test]
fn drawings_in_one_national_grid_kilometres_apart_lie_on_each_other() {
    let directory = tempfile::tempdir().unwrap();
    let drawing = |name: &str, x: f64| {
        let path = directory.path().join(name);
        let dxf = format!(
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
             0\nLINE\n8\nparcel\n10\n{x}\n20\n-1200000\n11\n{}\n21\n-1200000\n0\nENDSEC\n0\nEOF\n",
            x + 10.0
        );
        std::fs::write(&path, dxf).unwrap();
        path
    };
    let (mut app, mut bridge) = setup();
    let map = bridge
        .execute(
            &mut app,
            import_underlay(&drawing("map.dxf", -500_000.0)),
            false,
        )
        .unwrap_or_else(|code| panic!("{code}: {}", app.action_digest()));
    let map_offset: [f64; 2] =
        serde_json::from_value(map["underlay"]["offset_mm"].clone()).unwrap();
    for (name, x) in [("near.dxf", -501_500.0), ("far.dxf", -506_000.0)] {
        let plan = bridge
            .execute(&mut app, import_underlay(&drawing(name, x)), false)
            .unwrap_or_else(|code| panic!("{code}: {}", app.action_digest()));
        // Written back, it is read again as it was read: by the map's offset.
        let output = directory.path().join(format!("written-{name}"));
        bridge
            .execute(
                &mut app,
                super::underlay_objects::ask(
                    "drawing_export",
                    json!({"underlay_id": plan["underlay_id"], "path": output.display().to_string()}),
                ),
                false,
            )
            .unwrap_or_else(|code| panic!("{name}: {code}"));
        // Where the map, placed as read, has the plan's start.
        let start = [x * 1000.0 - map_offset[0], -1_200_000_000.0 - map_offset[1]];
        let found = bridge
            .execute(
                &mut app,
                Request::UnderlaySnap {
                    expected: None,
                    point_mm: [start[0] - 4.0, start[1] + 3.0],
                    to_mm: None,
                    radius_mm: None,
                    underlay_id: None,
                },
                false,
            )
            .unwrap();
        assert_eq!(
            found["endpoint"]["point_mm"],
            json!(start),
            "{name}: {found}"
        );
        assert_eq!(
            found["endpoint"]["drawing_mm"],
            json!([x * 1000.0, -1_200_000_000.0]),
            "{name}"
        );
        assert_eq!(
            plan["underlay"]["not_beside"],
            Value::Null,
            "{name}: {plan}"
        );
    }

    // Review 2026-10-31 P3 (UL-41): a plan 40 km away cannot lie where the grid puts it,
    // inside the model; it lies at its own middle, and the answer and the window say so.
    let remote = bridge
        .execute(
            &mut app,
            import_underlay(&drawing("remote.dxf", -540_000.0)),
            false,
        )
        .unwrap_or_else(|code| panic!("{code}: {}", app.action_digest()));
    let not_beside = &remote["underlay"]["not_beside"];
    assert_eq!(not_beside["underlay_id"], map["underlay_id"], "{remote}");
    let apart: [f64; 2] = serde_json::from_value(not_beside["apart_mm"].clone()).unwrap();
    assert!(
        (apart[0] + 40_000_000.0).abs() < 1_000.0 && apart[1].abs() < 1_000.0,
        "{remote}"
    );
    let digest = app.action_digest();
    assert!(digest.contains("40") && digest.contains("km"), "{digest}");
}

/// Review 2026-10-29 UL-60: a drawing moved on import and stood up as a view does not set
/// where the national grid lies: the map read after it is the first plan, placed as read,
/// and a site plan 1.5 km from it lies on it; before, both were placed by the view 20 km
/// away, too far to place them, and the plan stayed at its own middle.
#[test]
fn a_drawing_standing_as_a_view_does_not_place_the_national_grid() {
    let directory = tempfile::tempdir().unwrap();
    let drawing = |name: &str, x: f64| {
        let path = directory.path().join(name);
        let dxf = format!(
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
             0\nLINE\n8\nparcel\n10\n{x}\n20\n-1200000\n11\n{}\n21\n-1200000\n0\nENDSEC\n0\nEOF\n",
            x + 10.0
        );
        std::fs::write(&path, dxf).unwrap();
        path
    };
    let (mut app, mut bridge) = setup();
    let import = |app: &mut KetchupApp, bridge: &mut LiveBridge, name: &str, x: f64| {
        bridge
            .execute(app, import_underlay(&drawing(name, x)), false)
            .unwrap_or_else(|code| panic!("{code}: {}", app.action_digest()))
    };
    let view = import(&mut app, &mut bridge, "elevation.dxf", -520_000.0);
    let mut stand = json!({"underlay_id": view["underlay_id"], "plane": "front"});
    stand["expected"] = serde_json::to_value(app.live_bridge_stamp()).unwrap();
    bridge
        .execute(
            &mut app,
            super::underlay_objects::ask("drawing_view", stand),
            false,
        )
        .unwrap_or_else(|code| panic!("{code}: {:?}", take_error_details()));
    let map = import(&mut app, &mut bridge, "map.dxf", -500_000.0);
    let map_offset: [f64; 2] =
        serde_json::from_value(map["underlay"]["offset_mm"].clone()).unwrap();
    let x = -501_500.0;
    import(&mut app, &mut bridge, "near.dxf", x);
    // Where the map, placed as read, has the plan's start.
    let start = [x * 1000.0 - map_offset[0], -1_200_000_000.0 - map_offset[1]];
    let found = bridge
        .execute(
            &mut app,
            Request::UnderlaySnap {
                expected: None,
                point_mm: [start[0] - 4.0, start[1] + 3.0],
                to_mm: None,
                radius_mm: None,
                underlay_id: None,
            },
            false,
        )
        .unwrap();
    assert_eq!(found["endpoint"]["point_mm"], json!(start), "{found}");
}

/// `file action=fit_underlay`: the 10 m parcel line of a drawing in S-JTSK metres, its ends
/// picked where they are drawn, lands on a model edge turned a quarter; `underlay_snap`
/// then finds its end there and still names the drawing's own coordinates. Scaled onto an
/// edge twice as long it measures 20 m; two picks at one point are refused.
#[test]
fn a_client_fits_an_underlay_onto_two_model_points() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("site.dxf");
    let site = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n6\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n",
        "0\nLINE\n8\nparcel\n10\n-500000\n20\n-1200000\n11\n-499990\n21\n-1200000\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    std::fs::write(&path, site).unwrap();
    let (mut app, mut bridge) = setup();
    let answer = bridge
        .execute(&mut app, import_underlay(&path), false)
        .unwrap_or_else(|code| panic!("{code}: {}", app.action_digest()));
    let offset: [f64; 2] = serde_json::from_value(answer["underlay"]["offset_mm"].clone()).unwrap();
    let underlay_id = answer["underlay_id"].as_u64().unwrap();
    let start = [-500_000_000.0 - offset[0], -1_200_000_000.0 - offset[1]];
    let ends = [start, [start[0] + 10_000.0, start[1]]];
    let fit = |from_mm, to_mm, scale| Request::FitUnderlay {
        expected: None,
        underlay_id,
        from_mm,
        to_mm,
        scale,
    };
    let undo = app.undo_step_count();

    let edge = [[1_000.0, 0.0], [1_000.0, 10_000.0]];
    let fitted = bridge
        .execute(&mut app, fit(ends, edge, false), false)
        .unwrap();
    assert_eq!(fitted["fitted"], true, "{fitted}");
    assert_eq!(fitted["length_mismatch_mm"], 0.0);
    assert_eq!(app.undo_step_count(), undo + 1);
    let near_end = || Request::UnderlaySnap {
        expected: None,
        point_mm: [1_003.0, 10_000.0],
        to_mm: None,
        radius_mm: None,
        underlay_id: None,
    };
    let found = bridge.execute(&mut app, near_end(), false).unwrap();
    let end: [f64; 2] = serde_json::from_value(found["endpoint"]["point_mm"].clone()).unwrap();
    assert!(
        (end[0] - 1_000.0).hypot(end[1] - 10_000.0) < 1e-6,
        "{found}"
    );
    let drawing: [f64; 2] =
        serde_json::from_value(found["endpoint"]["drawing_mm"].clone()).unwrap();
    assert!((drawing[0] + 499_990_000.0).hypot(drawing[1] + 1_200_000_000.0) < 1e-3);
    assert!((found["line"]["length_mm"].as_f64().unwrap() - 10_000.0).abs() < 1e-6);

    let twice = [[1_000.0, 0.0], [1_000.0, 20_000.0]];
    let scaled = bridge
        .execute(&mut app, fit(edge, twice, true), false)
        .unwrap();
    assert!(
        (scaled["scale"].as_f64().unwrap() - 2.0).abs() < 1e-12,
        "{scaled}"
    );
    let found = bridge.execute(&mut app, near_end(), false).unwrap();
    assert!((found["line"]["length_mm"].as_f64().unwrap() - 20_000.0).abs() < 1e-6);

    let digest = app.canonical_digest();
    let point = [[5.0, 5.0], [5.0, 5.0]];
    let refused = bridge.execute(&mut app, fit(ends, point, false), false);
    assert_eq!(refused.unwrap_err(), "invalid_params");
    assert_eq!(app.canonical_digest(), digest);
}
