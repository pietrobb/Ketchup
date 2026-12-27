//! Where a client writes files (owner decision R1 of review 2026-11-19 og):
//! a new file anywhere the system lets the user write, unasked; never in the
//! system's own places; each file written listed for the Connect tab.

use super::*;
use crate::live_bridge::write_policy::{Place, refusal, system_place, system_places};

/// A closed profile in a DXF without a header, a model a DXF export writes
/// without an exact result.
const PROFILE_DXF: &[u8] = b"0\nSECTION\n2\nENTITIES\n\
0\nLWPOLYLINE\n8\nclosed\n90\n3\n70\n1\n\
10\n20\n20\n0\n10\n30\n20\n0\n10\n20\n20\n10\n\
0\nENDSEC\n0\nEOF\n";

fn export(path: &Path) -> Request {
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

fn import(path: &Path) -> Request {
    Request::Import {
        expected: None,
        path: path.display().to_string(),
        unit: Some("mm".to_owned()),
        as_underlay: false,
        revision_of: None,
        code_page: None,
    }
}

/// A window with a profile imported from a DXF, saved as
/// `project/house.ketchup` under `directory`.
fn saved_window(
    directory: &Path,
    dialogs: ScriptedFileDialogs,
) -> (KetchupApp, LiveBridge, PathBuf) {
    let mut app = KetchupApp::new().with_dialogs(Box::new(dialogs));
    let document = directory.join("project").join("house.ketchup");
    std::fs::create_dir_all(document.parent().unwrap()).unwrap();
    let mut bridge = transport::start(egui::Context::default()).unwrap();
    let source = document.with_file_name("profile.dxf");
    std::fs::write(&source, PROFILE_DXF).unwrap();
    bridge.execute(&mut app, import(&source), false).unwrap();
    let request = Request::SaveAs {
        expected: Some(app.live_bridge_stamp()),
        path: document.display().to_string(),
    };
    bridge.execute(&mut app, request, false).unwrap();
    (app, bridge, document)
}

/// Review 2026-11-08 §5.4 had a client export unasked only into the
/// document's folder, one in Open Recent or the temporary folder, and asked
/// in the window before any other; R1119og-SEC-800 found the question
/// protected nothing. Every folder the user may write into is written unasked
/// now, the document's and any other, one named Startup too when it is not
/// the system's.
#[test]
fn a_new_file_is_written_into_any_folder_of_the_users_unasked() {
    let directory = tempfile::tempdir().unwrap();
    let dialogs = ScriptedFileDialogs::new();
    let probe = dialogs.clone();
    let (mut app, mut bridge, document) = saved_window(directory.path(), dialogs);
    for written in [
        document.with_file_name("house.dxf"),
        directory.path().join("elsewhere").join("house.dxf"),
        directory
            .path()
            .join("Startup")
            .join("new")
            .join("house.dxf"),
    ] {
        std::fs::create_dir_all(written.parent().unwrap()).unwrap();
        bridge
            .execute(&mut app, export(&written), false)
            .unwrap_or_else(|code| panic!("{code}: {}", app.action_digest()));
        assert!(written.exists(), "{}", written.display());
    }
    let copy = directory.path().join("copies").join("house.ketchup");
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    let request = Request::SaveAs {
        expected: Some(app.live_bridge_stamp()),
        path: copy.display().to_string(),
    };
    bridge.execute(&mut app, request, false).unwrap();
    assert!(copy.exists());
    assert!(probe.high_risk_prompts().is_empty(), "nothing is asked");
}

/// The system's own places are refused, each with its reason: a folder that
/// starts programs at login and those under it, the system's folder and those
/// under it, and the drive's root only as itself, not its folders.
#[test]
fn a_system_place_is_named_by_the_folder_or_the_one_it_is_under() {
    let directory = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(directory.path()).unwrap();
    let startup = root.join("Start Menu").join("Startup");
    let windows = root.join("Windows");
    std::fs::create_dir_all(&startup).unwrap();
    std::fs::create_dir_all(&windows).unwrap();
    let places = [
        (startup.clone(), Place::Startup),
        (windows.clone(), Place::System),
        (root.clone(), Place::DriveRoot),
    ];
    assert_eq!(system_place(&startup, &places), Some(Place::Startup));
    assert_eq!(
        system_place(&startup.join("still").join("to make"), &places),
        Some(Place::Startup)
    );
    assert_eq!(
        system_place(&windows.join("System32"), &places),
        Some(Place::System)
    );
    assert_eq!(system_place(&root, &places), Some(Place::DriveRoot));
    assert_eq!(system_place(&root.join("Users"), &places), None);
    assert_eq!(system_place(&root.join("Start Menu"), &places), None);
    assert_eq!(system_place(&root.join("Windows-old"), &places), None);
    if cfg!(windows) {
        let shouted = PathBuf::from(windows.to_string_lossy().to_uppercase());
        assert_eq!(system_place(&shouted, &places), Some(Place::System));
    }
}

/// The Startup folders are where the shell keeps them, not only where the
/// environment says: a folder moved by "User Shell Folders" is still refused
/// (review 2026-11-20 ac P3).
#[cfg(windows)]
#[test]
fn the_startup_folders_the_shell_names_are_system_places() {
    let known = crate::live_bridge::write_policy::known_startup_folders();
    assert_eq!(known.len(), 2, "the user's and all users': {known:?}");
    let places = system_places();
    for folder in &known {
        assert!(
            places.contains(&(folder.clone(), Place::Startup)),
            "{folder:?} in {places:?}"
        );
        let inside = folder.join("run.cmd");
        if let Ok(Some(resolved)) = crate::live_bridge::write_policy::folder_of(&inside) {
            assert_eq!(system_place(&resolved, &places), Some(Place::Startup));
        }
    }
}

/// An empty or relative `XDG_CONFIG_HOME` named the relative folder
/// `autostart`, so `~/.config/autostart` was not refused (R1121ac P3); it is
/// refused whatever `XDG_CONFIG_HOME` says, and a valid one is refused too.
#[cfg(unix)]
#[test]
fn the_home_autostart_folder_is_refused_whatever_xdg_config_home_says() {
    for xdg in ["", "relative/config", "/elsewhere/config"] {
        let places = crate::live_bridge::write_policy::system_places_from(&|name| match name {
            "HOME" => Some(PathBuf::from("/home/user")),
            "XDG_CONFIG_HOME" => Some(PathBuf::from(xdg)),
            _ => None,
        });
        let home_autostart = (
            PathBuf::from("/home/user/.config/autostart"),
            Place::Startup,
        );
        assert!(places.contains(&home_autostart), "{xdg:?}: {places:?}");
        assert!(
            places.iter().all(|(folder, _)| folder.is_absolute()),
            "{xdg:?}: {places:?}"
        );
    }
    let places = crate::live_bridge::write_policy::system_places_from(&|name| {
        (name == "XDG_CONFIG_HOME").then(|| PathBuf::from("/elsewhere/config"))
    });
    let xdg_autostart = (PathBuf::from("/elsewhere/config/autostart"), Place::Startup);
    assert!(places.contains(&xdg_autostart), "{places:?}");
}

/// A file named at the root of the system drive is refused before anything
/// is written, saying which place and why.
#[test]
fn a_file_at_the_root_of_the_system_drive_is_refused_with_the_reason() {
    let places = system_places();
    let written = [Place::DriveRoot, Place::System]
        .into_iter()
        .filter_map(|kind| places.iter().find(|(_, place)| *place == kind))
        .map(|(folder, place)| (folder.join("ketchup-r1-test.dxf"), place.name()));
    let written: Vec<_> = written.collect();
    assert_eq!(written.len(), if cfg!(windows) { 2 } else { 1 });
    for (path, place) in written {
        assert_eq!(
            refusal(&export(&path)),
            Some("system_folder"),
            "{}",
            path.display()
        );
        let details = take_error_details().unwrap();
        assert_eq!(details["details"]["place"], place, "{details}");
        assert!(details.to_string().contains("so Kečup writes"), "{details}");
        assert!(!path.exists());
    }
}

/// Before, a folder that did not resolve was taken as one still to be made,
/// whatever kept it from resolving: a link in the project's folder whose
/// target is gone stood for a folder of the project, and what was written
/// there went to the target. Only a folder that is not there is still to be
/// made; the link answers its error.
#[cfg(unix)]
#[test]
fn a_link_whose_target_is_gone_is_no_folder_still_to_be_made() {
    use crate::live_bridge::write_policy::folder_of;
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let canonical = std::fs::canonicalize(&project).unwrap();
    assert_eq!(
        folder_of(&project.join("new").join("house.dxf")).unwrap(),
        Some(canonical.join("new"))
    );
    let link = project.join("link");
    std::os::unix::fs::symlink(directory.path().join("gone"), &link).unwrap();
    let error = folder_of(&link.join("house.dxf")).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    assert!(folder_of(&link.join("deeper").join("house.dxf")).is_err());
}

/// Review 2026-11-08 SEC-240 held for `save_as` only: `apply_and_verify` saved
/// the document under any name. It saves a `.ketchup` document only, in any
/// folder, as `save_as` does.
#[test]
fn apply_and_verify_saves_only_a_ketchup_document() {
    let directory = tempfile::tempdir().unwrap();
    let saved_at = |path: &Path| Request::ApplyAndVerify {
        expected: None,
        selection: None,
        program: program(),
        validators: Vec::new(),
        timeout_ms: 1,
        strict: false,
        save: Some(ApplyAndVerifySave::Path {
            path: path.display().to_string(),
        }),
    };
    let folder = directory.path().join("documents");
    std::fs::create_dir_all(&folder).unwrap();
    for refused in [folder.join("run.cmd"), folder.join(".house.ketchup")] {
        assert_eq!(refusal(&saved_at(&refused)), Some("invalid_path"));
    }
    assert_eq!(refusal(&saved_at(&folder.join("house.ketchup"))), None);
}

/// What a client writes over its connection is listed for the Connect tab:
/// the path and size of each file, the newest first; a request refused or
/// writing nothing adds none.
#[test]
fn each_file_a_client_writes_is_listed_for_the_connect_tab() {
    let directory = tempfile::tempdir().unwrap();
    let mut wire = Wire::new();
    let source = directory.path().join("profile.dxf");
    std::fs::write(&source, PROFILE_DXF).unwrap();
    wire.call(import(&source));
    assert!(wire.app.live.write_log.files().is_empty(), "an import");

    let first = directory.path().join("out").join("house.dxf");
    let second = directory.path().join("elsewhere").join("plan.dxf");
    for path in [&first, &second] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        wire.call(export(path));
    }
    let refused = wire.answer_within(export(&first), Duration::from_secs(60));
    assert!(!refused.ok, "the file is there: {:?}", refused.error);

    let files = wire.app.live.write_log.files();
    let listed: Vec<&Path> = files.iter().map(|file| file.path.as_path()).collect();
    // Each export with the report of what it lost beside it (review
    // 2026-11-20 ac P3: the report went unlisted).
    let report = |path: &Path| PathBuf::from(format!("{}.loss.txt", path.display()));
    let (second_report, first_report) = (report(&second), report(&first));
    assert_eq!(
        listed,
        [
            second.as_path(),
            second_report.as_path(),
            first.as_path(),
            first_report.as_path()
        ]
    );
    assert_eq!(
        files[0].bytes,
        Some(std::fs::metadata(&second).unwrap().len())
    );
    assert_eq!(files[0].at.len(), "12:00:00".len());
}

#[test]
fn connect_audits_the_users_overwrite_decision_and_actual_file_hashes() {
    use ketchup_model::graph::sha256_hex;
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("profile.dxf");
    let path = directory.path().join("audit.dxf");
    let original = b"original DXF\r\n";
    std::fs::write(&source, PROFILE_DXF).unwrap();
    std::fs::write(&path, original).unwrap();
    let dialogs = ScriptedFileDialogs::new()
        .queue_refused_high_risk()
        .queue_high_risk_approval(7);
    let mut wire = Wire::new();
    wire.app.dialogs = Box::new(dialogs.clone());
    wire.call(import(&source));
    let replace = || {
        let Request::Export(mut request) = export(&path) else {
            unreachable!()
        };
        request.overwrite = true;
        Request::Export(request)
    };
    let before = sha256_hex(&std::fs::read(&path).unwrap());
    for approve in [false, true] {
        let pending = wire.answer_within(replace(), Duration::from_secs(60));
        assert_eq!(
            pending.error.as_deref(),
            Some("awaiting_user_confirmation"),
            "{pending:?}"
        );
        wire.app.ask_client_replace();
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let reply = wire.answer_within(replace(), Duration::from_secs(60));
        let bytes = std::fs::read(&path).unwrap();
        let after = sha256_hex(&bytes);
        if approve {
            assert!(reply.ok, "{reply:?}");
            assert_ne!(before, after);
        } else {
            assert_eq!(reply.error.as_deref(), Some("export_declined"));
            assert_eq!(bytes, original);
            assert_eq!(before, after);
            assert!(!path.with_extension("dxf.loss.txt").exists());
        }
        use crate::live_bridge::write_log::Decision;
        let files = wire.app.live.write_log.files();
        let file = files
            .iter()
            .find(|file| file.path == path)
            .expect("missing decision");
        let entry = file.overwrite.as_ref().unwrap();
        assert_eq!(
            entry.decision,
            if approve {
                Decision::Approved
            } else {
                Decision::Declined
            }
        );
        assert_eq!(entry.before.as_ref(), Some(&before));
        assert_eq!(file.after.as_ref(), Some(&after));
        eprintln!("{entry:?} verified against {} bytes", bytes.len());
    }
    assert_eq!(dialogs.high_risk_prompts().len(), 2);
    let files = wire.app.live.write_log.files();
    assert_eq!(
        files.iter().filter(|file| file.path == path).count(),
        2,
        "both decisions"
    );
    let exported = sha256_hex(&std::fs::read(&path).unwrap());
    // Unlike the plan DXF, a GLB has a loss report that identifies the artifact.
    let glb = directory.path().join("own.glb");
    let mut own = Wire::connect(grounded_app());
    own.app.dialogs = Box::new(dialogs.clone());
    let Request::Export(mut request) = export(&glb) else {
        unreachable!()
    };
    request.export_format = "glb".to_owned();
    own.call(Request::Export(request.clone()));
    let hash = sha256_hex(&std::fs::read(&glb).unwrap());
    request.overwrite = true;
    own.call(Request::Export(request));
    assert_eq!(dialogs.high_risk_prompts().len(), 2, "unchanged own export");
    let files = own.app.live.write_log.files();
    let automatic = files[0].overwrite.as_ref().unwrap();
    assert_eq!(
        automatic.decision,
        crate::live_bridge::write_log::Decision::Automatic
    );
    assert_eq!(automatic.before.as_ref(), Some(&hash));
    assert_eq!(
        files[0].after,
        Some(sha256_hex(&std::fs::read(&glb).unwrap()))
    );

    use egui_kittest::kittest::Queryable as _;
    wire.app.live.harnesses = Some(Vec::new());
    let catalog = wire.app.catalog.clone();
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1600.0, 1800.0))
        .build_state(
            |ctx, app: &mut KetchupApp| {
                egui::CentralPanel::default().show(ctx, |ui| app.show_connect_ai(ui));
            },
            wire.app,
        );
    harness.run();
    for key in ["connect-ai-approved", "connect-ai-declined"] {
        assert!(harness.get_all_by_label(&catalog.text(key)).count() > 0);
    }
    let label = |key, hash| format!("{}: {hash}", catalog.text(key));
    assert_eq!(
        harness
            .get_all_by_label(&label("connect-ai-before", &before))
            .count(),
        2
    );
    harness.get_by_label(&label("connect-ai-after", &before));
    assert!(
        harness
            .get_all_by_label(&label("connect-ai-after", &exported))
            .count()
            > 0
    );
}

#[test]
fn connect_audits_only_the_lone_loss_report_as_overwritten() {
    use crate::live_bridge::write_log::Decision;
    use egui_kittest::kittest::{NodeT as _, Queryable as _, by};
    use ketchup_model::graph::sha256_hex;

    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("profile.dxf");
    let path = dir.path().join("audit.dxf");
    let report = path.with_extension("dxf.loss.txt");
    std::fs::write(&source, PROFILE_DXF).unwrap();
    std::fs::write(&report, b"my report\r\n").unwrap();
    let original = std::fs::read(&report).unwrap();
    let before = sha256_hex(&original);
    let dialogs = ScriptedFileDialogs::new()
        .queue_refused_high_risk()
        .queue_high_risk_approval(7);
    let mut wire = Wire::new();
    wire.app.dialogs = Box::new(dialogs.clone());
    wire.call(import(&source));
    let Request::Export(mut request) = export(&path) else {
        unreachable!()
    };
    request.overwrite = true;
    let send = |wire: &mut Wire| {
        wire.answer_within(Request::Export(request.clone()), Duration::from_secs(60))
    };
    let log = wire.app.live.write_log.clone();
    let mut rows = Vec::new();
    let catalog = wire.app.catalog.clone();
    for (decision, key) in [
        (Decision::Declined, "connect-ai-declined"),
        (Decision::Approved, "connect-ai-approved"),
    ] {
        let pending = send(&mut wire);
        assert_eq!(pending.error.as_deref(), Some("awaiting_user_confirmation"));
        assert_eq!(log.files().len(), rows.len());
        wire.app.ask_client_replace();
        assert!(!path.try_exists().unwrap());
        assert_eq!(std::fs::read(&report).unwrap(), original);
        let at_decision = log.files();
        assert_eq!(at_decision.len(), 1, "only the refusal until a write");
        let reply = send(&mut wire);
        let files = log.files();
        let bytes = std::fs::read(&report).unwrap();
        let after = sha256_hex(&bytes);
        let file = if decision == Decision::Declined {
            assert_eq!(reply.error.as_deref(), Some("export_declined"));
            assert!(!path.try_exists().unwrap());
            assert_eq!(bytes, original);
            assert_eq!(files, at_decision, "retry duplicated the refusal");
            &files[0]
        } else {
            assert!(reply.ok, "{reply:?}");
            assert_eq!(files.len(), 3);
            assert_eq!(files[2..], at_decision);
            assert_eq!(files[0].path, path);
            assert!(files[0].overwrite.is_none());
            let dxf = sha256_hex(&std::fs::read(&path).unwrap());
            assert_ne!(before, after);
            assert_ne!(after, dxf);
            eprintln!("new audit.dxf: {dxf}, no overwrite");
            &files[1]
        };
        assert_eq!(file.path, report);
        assert_eq!(file.bytes, Some(bytes.len() as u64));
        let entry = file.overwrite.as_ref().unwrap();
        assert_eq!(entry.decision, decision);
        assert_eq!(entry.before.as_ref(), Some(&before));
        assert_eq!(file.after.as_ref(), Some(&after));
        rows.push([
            report.display().to_string(),
            catalog.text(key),
            format!("{}: {before}", catalog.text("connect-ai-before")),
            format!("{}: {after}", catalog.text("connect-ai-after")),
        ]);
        eprintln!(
            "audit.dxf.loss.txt: {entry:?} verified against {} bytes",
            bytes.len()
        );
    }
    let prompts = dialogs.high_risk_prompts();
    assert_eq!(prompts.len(), 2);
    assert!(prompts.iter().all(|p| p.contains("audit.dxf.loss.txt")));

    wire.app.live.harnesses = Some(Vec::new());
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1600.0, 1800.0))
        .build_state(
            |ctx, app: &mut KetchupApp| {
                egui::CentralPanel::default().show(ctx, |ui| app.show_connect_ai(ui));
            },
            wire.app,
        );
    harness.run();
    // Skip the restore panel, which also names both files but has no audit rows.
    let labels: Vec<_> = harness
        .query_all(by().role(egui::accesskit::Role::Label))
        .filter_map(|node| node.accesskit_node().value())
        .skip_while(|text| !text.contains("MCP / Live"))
        .filter(|text| !text.contains("MCP / Live"))
        .collect();
    let dxf = sha256_hex(&std::fs::read(&path).unwrap());
    let mut expected = vec![
        path.display().to_string(),
        format!("{}: {dxf}", catalog.text("connect-ai-after")),
    ];
    expected.extend(rows.into_iter().rev().flatten());
    assert!(labels.starts_with(&expected), "{labels:?} vs {expected:?}");
}

#[test]
fn connect_audits_a_dxf_pair_only_as_written_after_both_approvals() {
    retry_dxf_pair_after_report_refusal(false);
}

#[test]
fn connect_asks_again_for_a_dxf_edited_after_report_refusal() {
    retry_dxf_pair_after_report_refusal(true);
}

fn retry_dxf_pair_after_report_refusal(edit_dxf: bool) {
    use crate::live_bridge::write_log::Decision;
    use ketchup_model::graph::sha256_hex;

    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("profile.dxf");
    let path = dir.path().join("pair.dxf");
    let report = path.with_extension("dxf.loss.txt");
    std::fs::write(&source, PROFILE_DXF).unwrap();
    std::fs::write(&path, b"original DXF\r\n").unwrap();
    std::fs::write(&report, b"original report\r\n").unwrap();
    let snapshot = || {
        [&path, &report].map(|p| {
            (
                std::fs::read(p).unwrap(),
                std::fs::metadata(p).unwrap().modified().unwrap(),
            )
        })
    };
    let original = snapshot();
    let dialogs = ScriptedFileDialogs::new()
        .queue_high_risk_approval(7)
        .queue_refused_high_risk();
    let dialogs = if edit_dxf {
        dialogs.queue_refused_high_risk()
    } else {
        dialogs
    };
    let dialogs = dialogs.queue_high_risk_approval(7);
    let mut wire = Wire::new();
    wire.app.dialogs = Box::new(dialogs.clone());
    wire.call(import(&source));
    let Request::Export(mut request) = export(&path) else {
        unreachable!()
    };
    request.overwrite = true;
    let send = |wire: &mut Wire| {
        wire.answer_within(Request::Export(request.clone()), Duration::from_secs(60))
    };
    let log = wire.app.live.write_log.clone();
    let pending = send(&mut wire);
    assert_eq!(pending.error.as_deref(), Some("awaiting_user_confirmation"));
    assert!(log.files().is_empty());
    wire.app.ask_client_replace();
    let prompts = dialogs.high_risk_prompts();
    assert_eq!(prompts.len(), 2);
    assert!(prompts[0].contains("pair.dxf") && !prompts[0].contains("pair.dxf.loss.txt"));
    assert!(prompts[1].contains("pair.dxf.loss.txt"));
    assert_eq!(snapshot(), original);
    let declined = log.files();
    assert_eq!(declined.len(), 1);
    assert_eq!(declined[0].path, report);
    let refusal = declined[0].overwrite.as_ref().unwrap();
    assert_eq!(refusal.decision, Decision::Declined);
    assert_eq!(refusal.before, Some(sha256_hex(&original[1].0)));
    assert_eq!(declined[0].after, refusal.before);
    let reply = send(&mut wire);
    assert_eq!(reply.error.as_deref(), Some("export_declined"));
    assert_eq!(snapshot(), original);
    assert_eq!(log.files(), declined);
    assert!(log.previous().is_none());
    eprintln!("pair.dxf.loss.txt: {refusal:?}; both files unchanged, no write logged");

    if edit_dxf {
        std::fs::write(&path, b"modified DXF\r\n").unwrap();
        let edited = snapshot();
        assert_eq!(edited[0].0.len(), original[0].0.len());
        assert_ne!(edited[0].0, original[0].0);
        assert_eq!(edited[1], original[1]);
        let pending = send(&mut wire);
        assert_eq!(pending.error.as_deref(), Some("awaiting_user_confirmation"));
        assert_eq!(snapshot(), edited);
        assert_eq!(log.files(), declined);
        wire.app.ask_client_replace();
        let prompts = dialogs.high_risk_prompts();
        assert_eq!(prompts.len(), 4);
        assert!(prompts[2].contains("pair.dxf") && !prompts[2].contains("pair.dxf.loss.txt"));
        assert!(prompts[3].contains("pair.dxf.loss.txt"));
        assert_eq!(snapshot(), edited);
        let refused = log.files();
        assert_eq!(refused.len(), 2);
        assert_eq!(refused[1..], declined);
        assert_eq!(refused[0].path, path);
        let entry = refused[0].overwrite.as_ref().unwrap();
        assert_eq!(entry.decision, Decision::Declined);
        assert_eq!(entry.before, Some(sha256_hex(&edited[0].0)));
        assert_eq!(refused[0].after, entry.before);
        let reply = send(&mut wire);
        assert_eq!(reply.error.as_deref(), Some("export_declined"));
        assert_eq!(snapshot(), edited);
        assert_eq!(log.files(), refused);
        assert!(log.previous().is_none());
        eprintln!("pair.dxf: {entry:?}; report approved, export_declined, both files unchanged");
        return;
    }

    // The approval still holds for the unchanged DXF, not for the refused report.
    let pending = send(&mut wire);
    assert_eq!(pending.error.as_deref(), Some("awaiting_user_confirmation"));
    wire.app.ask_client_replace();
    let prompts = dialogs.high_risk_prompts();
    assert_eq!(prompts.len(), 3);
    assert!(prompts[2].contains("pair.dxf.loss.txt"));
    assert_eq!(snapshot(), original);
    assert_eq!(log.files(), declined);
    let reply = send(&mut wire);
    assert!(reply.ok, "{reply:?}");
    let result = reply.result.unwrap();
    assert_eq!(result["path"], path.display().to_string());
    assert_eq!(result["loss_report"], report.display().to_string());
    let written = snapshot();
    let dxf = std::str::from_utf8(&written[0].0).unwrap();
    let loss = std::str::from_utf8(&written[1].0).unwrap();
    assert!(dxf.trim_end().ends_with("EOF"));
    assert!(loss.contains("schema=ketchup.dxf-profile-export.v1"));
    let files = log.files();
    assert_eq!(files.len(), 3);
    assert_eq!(files[2..], declined);
    for (i, target) in [&path, &report].into_iter().enumerate() {
        let file = files[..2].iter().find(|f| f.path == *target).unwrap();
        let bytes = &written[i].0;
        assert_ne!(bytes, &original[i].0);
        assert_eq!(file.bytes, Some(bytes.len() as u64));
        assert!(!file.removed);
        let entry = file.overwrite.as_ref().unwrap();
        assert_eq!(entry.decision, Decision::Approved);
        assert_eq!(entry.before, Some(sha256_hex(&original[i].0)));
        assert_eq!(file.after, Some(sha256_hex(bytes)));
        eprintln!(
            "{}: {entry:?} verified against {} bytes",
            target.display(),
            bytes.len()
        );
    }
}

#[test]
fn connect_separates_plugin_edits_from_client_overwrites() {
    use super::run_plugin::{folder_request, height, height_folder, plugin_wire_answering};
    use crate::live_bridge::write_log::{Decision, PluginDecision};
    use egui_kittest::kittest::Queryable as _;
    use ketchup_model::graph::sha256_hex;

    let _turn = crate::live_bridge::measurement::tests::integration_support::file_turn();
    let directory = tempfile::tempdir().unwrap();
    let (folder, _) = height_folder(directory.path());
    let path = directory.path().join("height.glb");
    let original = b"previous model\r\n";
    std::fs::write(&path, original).unwrap();
    let modified = || std::fs::metadata(&path).unwrap().modified().unwrap();
    let at = modified();
    let dialogs = ScriptedFileDialogs::new()
        .queue_high_risk_approval(1)
        .queue_refused_high_risk()
        .queue_high_risk_approval(7);
    let mut wire = plugin_wire_answering(dialogs.clone());
    let target = wire.app.live_bridge_stamp();
    let plugin = folder_request(&folder, json!({"height_mm": 35.0}));
    let mut with_save = json!(plugin);
    with_save["save"] = json!({"path": path});
    assert!(serde_json::from_value::<RunPluginRequest>(with_save).is_err());
    wire.call_within(Request::RunPlugin(plugin), Duration::from_secs(120));
    assert_eq!(height(&wire.app), 35.0);
    assert!(wire.app.live.write_log.files().is_empty());
    assert_eq!(std::fs::read(&path).unwrap(), original);
    let plugins = wire.app.live.write_log.plugins();
    assert_eq!(plugins.len(), 1);
    let entry = &plugins[0];
    assert!(entry.published && entry.error.is_none());
    assert!(matches!(entry.decision, PluginDecision::Approved));
    assert_eq!(entry.identity.principal, 7001);
    let (name, hash) = &entry.identity.sources[0];
    assert_eq!(name, &format!("Height ({})", folder.display()));
    assert!(dialogs.high_risk_prompts()[0].contains(hash));

    let Request::Export(mut request) = export(&path) else {
        unreachable!()
    };
    request.export_format = "glb".into();
    request.overwrite = true;
    let replace = || Request::Export(request.clone());
    let timeout = Duration::from_secs(60);
    for decision in [Decision::Declined, Decision::Approved] {
        let pending = wire.answer_within(replace(), timeout);
        assert_eq!(
            pending.error.as_deref(),
            Some("awaiting_user_confirmation"),
            "{pending:?}"
        );
        wire.app.ask_client_replace();
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let reply = wire.answer_within(replace(), timeout);
        let bytes = std::fs::read(&path).unwrap();
        if decision == Decision::Declined {
            assert_eq!(reply.error.as_deref(), Some("export_declined"));
            assert_eq!(bytes, original);
            assert_eq!(modified(), at);
            assert!(!path.with_extension("glb.loss.txt").exists());
        } else {
            assert!(reply.ok, "{reply:?}");
            assert!(bytes.starts_with(b"glTF"));
        }
        let files = wire.app.live.write_log.files();
        let file = files.iter().find(|f| f.path == path).unwrap();
        let audit = file.overwrite.as_ref().unwrap();
        assert_eq!(audit.decision, decision);
        assert_eq!(audit.before, Some(sha256_hex(original)));
        assert_eq!(file.after, Some(sha256_hex(&bytes)));
        eprintln!("height.glb {audit:?}, {} bytes", bytes.len());
    }
    let prompts = dialogs.high_risk_prompts();
    assert_eq!(prompts.len(), 3);
    assert!(prompts[1..].iter().all(|p| p.contains("height.glb")));
    assert_eq!(wire.app.live.write_log.plugins().len(), 1);
    wire.app.live.harnesses = Some(Vec::new());
    let catalog = wire.app.catalog.clone();
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1600.0, 2400.0))
        .build_state(
            |ctx, app: &mut KetchupApp| {
                egui::CentralPanel::default().show(ctx, |ui| app.show_connect_ai(ui));
            },
            wire.app,
        );
    harness.run();
    harness.get_by_label(name);
    harness.get_by_label_contains(hash);
    harness.get_by_label_contains(&catalog.text("connect-plugin-approved"));
    harness.get_by_label(&catalog.text("plugins-published"));
    harness.get_by_label(&catalog.text("connect-ai-declined"));
    harness.get_by_label(&catalog.text("connect-ai-approved"));
    let document = catalog.format(
        "connect-plugin-target",
        &BTreeMap::from([
            ("id", target.document_id.to_string()),
            ("revision", target.revision.to_string()),
        ]),
    );
    assert!(document.contains(&target.document_id.to_string()));
    harness.get_by_label(&document);
    assert_eq!(harness.get_all_by_label_contains("MCP / Live").count(), 3);
}

#[test]
fn connect_restores_the_last_ai_export_only_on_request() {
    use egui_kittest::kittest::Queryable as _;
    use ketchup_model::graph::sha256_hex;
    for with_report in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.dxf");
        let path = dir.path().join("restore.dxf");
        let report = path.with_extension("dxf.loss.txt");
        std::fs::write(&source, PROFILE_DXF).unwrap();
        std::fs::write(&path, b"original DXF\r\n").unwrap();
        if with_report {
            std::fs::write(&report, b"original report\r\n").unwrap();
        }
        let read = || (std::fs::read(&path).unwrap(), std::fs::read(&report).ok());
        let original = read();
        let mut wire = Wire::new();
        let dialogs = ScriptedFileDialogs::new().always_confirm_high_risk_as(7);
        wire.app.dialogs = Box::new(dialogs.clone());
        wire.call(import(&source));
        let Request::Export(mut request) = export(&path) else {
            unreachable!()
        };
        request.overwrite = true;
        let pending = wire.answer_within(Request::Export(request.clone()), Duration::from_secs(60));
        assert_eq!(pending.error.as_deref(), Some("awaiting_user_confirmation"));
        wire.app.ask_client_replace();
        assert_eq!(
            dialogs.high_risk_prompts().len(),
            1 + usize::from(with_report)
        );
        assert_eq!(read(), original);
        wire.call(Request::Export(request));
        let published = read();
        assert_ne!(published.0, original.0);
        assert_ne!(published.1, original.1);
        wire.app.live.harnesses = Some(Vec::new());
        let catalog = wire.app.catalog.clone();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1600.0, 1800.0))
            .build_state(
                |ctx, app: &mut KetchupApp| {
                    egui::CentralPanel::default().show(ctx, |ui| app.show_connect_ai(ui));
                },
                wire.app,
            );
        harness.run();
        assert_eq!(read(), published);
        let button = catalog.text("connect-ai-restore");
        let backups = harness.state().live.write_log.previous().unwrap().backups();
        assert_eq!(backups.len(), 1 + usize::from(with_report));
        assert_eq!(std::fs::read(&backups[0]).unwrap(), original.0);
        if let Some(bytes) = &original.1 {
            assert_eq!(&std::fs::read(&backups[1]).unwrap(), bytes);
        }
        let mut paths = vec![path.clone(), report.clone()];
        paths.extend(backups.iter().cloned());
        for changed in &paths {
            let saved = std::fs::read(changed).unwrap();
            let mut altered = saved.clone();
            altered[0] ^= 1;
            std::fs::write(changed, altered).unwrap();
            let snapshot = || {
                paths
                    .iter()
                    .map(|p| {
                        (
                            std::fs::read(p).unwrap(),
                            std::fs::metadata(p).unwrap().modified().unwrap(),
                        )
                    })
                    .collect::<Vec<_>>()
            };
            let untouched = snapshot();
            harness.get_by_label(&button).click();
            harness.run();
            assert!(
                harness
                    .state()
                    .digest
                    .contains(&catalog.text("connect-ai-restore-blocked"))
            );
            assert_eq!(snapshot(), untouched, "changed {changed:?}");
            std::fs::write(changed, saved).unwrap();
        }
        harness.get_by_label(&button).click();
        harness.run();
        let restored = read();
        for (before, after, now) in [
            (
                Some(original.0.as_slice()),
                Some(published.0.as_slice()),
                Some(restored.0.as_slice()),
            ),
            (
                original.1.as_deref(),
                published.1.as_deref(),
                restored.1.as_deref(),
            ),
        ] {
            eprintln!(
                "{:?} -> {:?} -> {:?}",
                before.map(sha256_hex),
                after.map(sha256_hex),
                now.map(sha256_hex)
            );
            assert_eq!(before.map(sha256_hex), now.map(sha256_hex));
            assert_eq!(before, now);
        }
        assert_eq!(report.exists(), with_report);
        assert_eq!(harness.state().digest, catalog.text("connect-ai-restored"));
        assert_eq!(
            harness
                .state_mut()
                .client_overwrite_consent(&path)
                .unwrap_err()
                .code(),
            "side_effect.awaiting_user"
        );
        assert!(backups.iter().all(|p| !p.exists()));
        assert!(harness.query_by_label(&button).is_none());
    }
}

#[test]
fn connect_restores_a_lone_loss_report_and_asks_again_before_replacing_it() {
    use egui_kittest::kittest::Queryable as _;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.dxf");
    let path = dir.path().join("restore.dxf");
    let report = path.with_extension("dxf.loss.txt");
    let original = b"original report\r\n";
    std::fs::write(&source, PROFILE_DXF).unwrap();
    std::fs::write(&report, original).unwrap();
    let assert_original = || {
        assert!(!path.try_exists().unwrap());
        assert_eq!(std::fs::read(&report).unwrap(), original);
    };
    let dialogs = ScriptedFileDialogs::new()
        .queue_high_risk_approval(7)
        .queue_refused_high_risk();
    let mut wire = Wire::new();
    wire.app.dialogs = Box::new(dialogs.clone());
    wire.call(import(&source));
    let Request::Export(mut request) = export(&path) else {
        unreachable!()
    };
    request.overwrite = true;
    let ask = |wire: &mut Wire| {
        let pending = wire.answer_within(Request::Export(request.clone()), Duration::from_secs(60));
        assert_eq!(pending.error.as_deref(), Some("awaiting_user_confirmation"));
        assert_original();
        wire.app.ask_client_replace();
        assert_original();
    };
    let modified = || std::fs::metadata(&report).unwrap().modified().unwrap();
    let before = modified();
    ask(&mut wire);
    let prompts = dialogs.high_risk_prompts();
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].contains("restore.dxf.loss.txt"));
    assert_eq!(modified(), before);
    wire.call(Request::Export(request.clone()));
    let dxf = std::fs::read(&path).unwrap();
    let published = std::fs::read(&report).unwrap();
    assert!(!dxf.is_empty());
    assert_ne!(published, original);
    let backups = wire.app.live.write_log.previous().unwrap().backups();
    assert_eq!(backups.len(), 1);
    assert_eq!(std::fs::read(&backups[0]).unwrap(), original);

    wire.app.live.harnesses = Some(Vec::new());
    let catalog = wire.app.catalog.clone();
    let button = catalog.text("connect-ai-restore");
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1600.0, 1800.0))
        .build_state(
            |ctx, wire: &mut Wire| {
                egui::CentralPanel::default().show(ctx, |ui| wire.app.show_connect_ai(ui));
            },
            wire,
        );
    harness.run();
    assert_eq!(std::fs::read(&path).unwrap(), dxf);
    assert_eq!(std::fs::read(&report).unwrap(), published);
    harness.get_by_label(&button).click();
    harness.run();
    assert_original();
    assert_eq!(
        harness.state().app.digest,
        catalog.text("connect-ai-restored")
    );
    assert!(!backups[0].try_exists().unwrap());
    assert!(harness.query_by_label(&button).is_none());

    ask(harness.state_mut());
    let prompts = dialogs.high_risk_prompts();
    assert_eq!(prompts.len(), 2);
    assert!(prompts[1].contains("restore.dxf.loss.txt"));
    eprintln!(
        "restore.dxf.loss.txt: consent before write, DXF {} bytes, report {} -> {} -> {} bytes, DXF absent, button gone, fresh consent requested",
        dxf.len(),
        original.len(),
        published.len(),
        std::fs::read(&report).unwrap().len()
    );
}

#[test]
fn a_later_ai_export_retires_the_previous_restore_action() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.dxf");
    let first = dir.path().join("first.dxf");
    let second = dir.path().join("second.dxf");
    std::fs::write(&source, PROFILE_DXF).unwrap();
    std::fs::write(&first, b"original").unwrap();
    let mut wire = Wire::new();
    wire.app.dialogs = Box::new(ScriptedFileDialogs::new().always_confirm_high_risk_as(7));
    wire.call(import(&source));
    let Request::Export(mut request) = export(&first) else {
        unreachable!()
    };
    request.overwrite = true;
    let pending = wire.answer_within(Request::Export(request.clone()), Duration::from_secs(60));
    assert_eq!(pending.error.as_deref(), Some("awaiting_user_confirmation"));
    wire.app.ask_client_replace();
    wire.call(Request::Export(request));
    let shown = wire.app.live.write_log.previous().unwrap();
    let published = std::fs::read(&first).unwrap();
    wire.call(export(&second));
    assert!(wire.app.live.write_log.previous().is_none());
    assert!(wire.app.live.write_log.restore(&shown).is_err());
    assert_eq!(std::fs::read(&first).unwrap(), published);
}

/// A save to the document's own file names no path, and was not listed
/// (review 2026-11-20 ac P3); it is, as the save as before it.
#[test]
fn a_save_in_place_is_listed_as_its_document() {
    let directory = tempfile::tempdir().unwrap();
    let mut wire = Wire::new();
    let path = directory.path().join("house.ketchup");
    wire.call(Request::SaveAs {
        expected: None,
        path: path.display().to_string(),
    });
    wire.call(Request::Save { expected: None });
    let files = wire.app.live.write_log.files();
    let listed: Vec<&Path> = files.iter().map(|file| file.path.as_path()).collect();
    assert_eq!(listed, [path.as_path(), path.as_path()]);
}

/// `apply_and_verify` saving to the document's own file names no path either,
/// and went unlisted as `save` did (review 2026-11-20 ac P3); it is listed.
#[test]
fn an_edit_saved_in_place_is_listed_as_its_document() {
    let directory = tempfile::tempdir().unwrap();
    let mut wire = Wire::connect(grounded_app());
    let path = directory.path().join("house.ketchup");
    wire.call(Request::SaveAs {
        expected: None,
        path: path.display().to_string(),
    });
    let report = wire.call(Request::ApplyAndVerify {
        expected: None,
        selection: Some(vec![]),
        program: program(),
        validators: mandatory_validators(),
        timeout_ms: MAX_APPLY_VERIFY_TIMEOUT_MS,
        strict: false,
        save: Some(ApplyAndVerifySave::Current {}),
    });
    let report = report.result.unwrap();
    assert_eq!(report["saved"], true, "{report}");
    let files = wire.app.live.write_log.files();
    let listed: Vec<&Path> = files.iter().map(|file| file.path.as_path()).collect();
    assert_eq!(listed, [path.as_path(), path.as_path()]);
}
