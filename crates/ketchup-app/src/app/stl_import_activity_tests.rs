//! File > Import STL in the window (#2999 LM-6): the file is read and its review
//! prepared on a thread while the window shows it, Cancel drops the review, a
//! unit chosen in the review is prepared the same way, and Import verifies and
//! builds the reviewed proposal on a thread.
use crate::tests::shell::step_until;
use crate::*;
use egui_kittest::kittest::Queryable as _;

const TETRAHEDRON: &[u8] = b"solid tetrahedron\n\
 facet normal 0 0 -1\n  outer loop\n   vertex 0 0 0\n   vertex 0 1 0\n   vertex 1 0 0\n  endloop\n endfacet\n\
 facet normal 0 -1 0\n  outer loop\n   vertex 0 0 0\n   vertex 1 0 0\n   vertex 0 0 1\n  endloop\n endfacet\n\
 facet normal -1 0 0\n  outer loop\n   vertex 0 0 0\n   vertex 0 0 1\n   vertex 0 1 0\n  endloop\n endfacet\n\
 facet normal 1 1 1\n  outer loop\n   vertex 1 0 0\n   vertex 0 1 0\n   vertex 0 0 1\n  endloop\n endfacet\n\
endsolid tetrahedron\n";

fn shell(app: KetchupApp) -> egui_kittest::Harness<'static, KetchupApp> {
    egui_kittest::Harness::builder()
        .with_size(Vec2::new(1600.0, 1200.0))
        .build_state(|context, app: &mut KetchupApp| app.ui(context), app)
}

/// Polls the Import as the end of every frame does, with no window context,
/// until it is published.
fn publish_import(app: &mut KetchupApp, context: &egui::Context) {
    for _ in 0..60_000 {
        if app.file.activity.stl_importing.is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
        app.poll_stl_import(context);
    }
    panic!("not imported: {}", app.digest);
}

/// A review that does not end by itself keeps the window painting and says
/// what it does; Escape drops it, and its late result opens nothing.
#[test]
fn an_stl_review_being_prepared_leaves_the_window_working_and_cancel_drops_it() {
    let mut harness = shell(KetchupApp::new());
    harness.step();
    let digest = harness.state().document.history_digest();
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let (finished, completion) = std::sync::mpsc::channel();
    let context = harness.ctx.clone();
    harness
        .state_mut()
        .queue_stl_review(PathBuf::from("large.stl"), false, &context, move |_| {
            // Held until the test has pressed Escape, as a large file still parsed.
            gate.recv_timeout(Duration::from_secs(10)).unwrap();
            finished.send(()).unwrap();
            Err(ImportError::failed(ImportFormat::Stl, "late"))
        });
    let label = harness.state().file_activity_label().expect("busy");
    for _ in 0..4 {
        harness.step();
        assert!(
            harness
                .query_all(egui_kittest::kittest::by().label(&label))
                .next()
                .is_some(),
            "{label}"
        );
    }
    harness.input_mut().events.push(egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    assert!(harness.state().file.activity.stl_reviewing.is_none());
    release.send(()).unwrap();
    completion.recv_timeout(Duration::from_secs(10)).unwrap();
    harness.step();
    assert!(harness.state().modal.get::<PendingStlImport>().is_none());
    assert!(!harness.state().digest.contains("late"));
    assert_eq!(harness.state().document.history_digest(), digest);
}

/// The menu's STL import returns at once and the review opens when its
/// thread ends; another unit is prepared on a thread too, from the same bytes.
#[test]
fn an_stl_review_and_its_unit_change_are_prepared_on_a_thread() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("threaded.stl");
    std::fs::write(&path, TETRAHEDRON).unwrap();
    let dialogs = dialogs::ScriptedFileDialogs::new().queue_import(ImportFormat::Stl, &path);
    let mut harness = shell(KetchupApp::new().with_dialogs(Box::new(dialogs)));
    harness.step();

    let context = harness.ctx.clone();
    let app = harness.state_mut();
    app.file.activity.context = Some(context.clone());
    app.dispatch_file_command(AppCommand::ImportMeshStl);
    assert!(app.file.activity.stl_reviewing.is_some());
    assert!(app.modal.get::<PendingStlImport>().is_none());
    step_until(
        &mut harness,
        Duration::from_secs(60),
        "the STL file was not reviewed",
        |app| app.file.activity.stl_reviewing.is_none(),
    );
    let app = harness.state_mut();
    let reviewed = app
        .modal
        .get::<PendingStlImport>()
        .cloned()
        .unwrap_or_else(|| panic!("no review: {}", app.action_digest()));
    assert_eq!(reviewed.plan.source.unit, ImportLengthUnit::Millimetre);

    // The file is gone, so the new unit can only come from the reviewed bytes.
    std::fs::remove_file(&path).unwrap();
    let mut source = reviewed.plan.source.clone();
    source.unit = ImportLengthUnit::Centimetre;
    app.file.activity.context = Some(context);
    app.start_stl_unit_review(source);
    assert!(app.file.activity.stl_reviewing.is_some());
    step_until(
        &mut harness,
        Duration::from_secs(60),
        "the STL review was not prepared in another unit",
        |app| app.file.activity.stl_reviewing.is_none(),
    );
    let app = harness.state_mut();
    let pending = app
        .modal
        .remove::<PendingStlImport>()
        .expect("the review stays open");
    assert_eq!(pending.plan.source.unit, ImportLengthUnit::Centimetre);
    assert_eq!(pending.review_error, None);
    assert_ne!(pending.plan.review, reviewed.plan.review);
    let receipts = app.import_receipt_count();
    app.import_stl_from(&pending)
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(app.import_receipt_count(), receipts + 1);
}

/// The review of a tetrahedron STL written into `directory`, prepared here.
fn reviewed_tetrahedron(app: &mut KetchupApp, directory: &Path) -> PendingStlImport {
    let path = directory.join("imported.stl");
    std::fs::write(&path, TETRAHEDRON).unwrap();
    app.file.activity.context = None;
    app.start_stl_import_review(path);
    app.modal
        .remove::<PendingStlImport>()
        .unwrap_or_else(|| panic!("no review: {}", app.action_digest()))
}

/// Import returns at once; the reviewed proposal is verified and built on a
/// thread and the window publishes it as one undoable import.
#[test]
fn an_stl_import_is_verified_and_built_on_a_thread() {
    let directory = tempfile::tempdir().unwrap();
    let mut harness = shell(KetchupApp::new());
    harness.step();
    let context = harness.ctx.clone();
    let app = harness.state_mut();
    let pending = reviewed_tetrahedron(app, directory.path());
    let (receipts, undo) = (app.import_receipt_count(), app.undo_step_count());
    app.file.activity.context = Some(context);
    app.start_stl_import(pending);
    assert!(app.file.activity.stl_importing.is_some());
    assert_eq!(app.import_receipt_count(), receipts);
    step_until(
        &mut harness,
        Duration::from_secs(60),
        "the STL file was not imported",
        |app| app.file.activity.stl_importing.is_none(),
    );
    let app = harness.state();
    assert_eq!(app.import_receipt_count(), receipts + 1, "{}", app.digest);
    assert_eq!(app.undo_step_count(), undo + 1);
}

/// In a saved model the frame that publishes the Import leaves its
/// work-recovery checkpoint to a thread (0.45 s for 2.6 million triangles);
/// the checkpoint is there once that thread ends.
#[test]
fn an_stl_import_into_a_saved_model_writes_its_checkpoint_on_a_thread() {
    let directory = tempfile::tempdir().unwrap();
    let saved = directory.path().join("saved.ketchup");
    let mut harness = shell(KetchupApp::new());
    harness.step();
    let context = harness.ctx.clone();
    let app = harness.state_mut();
    assert!(app.save_document_to(&saved), "{}", app.digest);
    let pending = reviewed_tetrahedron(app, directory.path());
    let receipts = app.import_receipt_count();
    app.file.activity.context = Some(context.clone());
    app.start_stl_import(pending);
    // As at the end of a frame, where activities are polled.
    app.file.activity.context = None;
    publish_import(app, &context);
    assert_eq!(app.import_receipt_count(), receipts + 1, "{}", app.digest);
    assert!(
        app.file.activity.checkpointing.is_some(),
        "the publishing frame wrote the checkpoint itself"
    );
    step_until(
        &mut harness,
        Duration::from_secs(60),
        "the checkpoint was not written",
        |app| app.file.activity.checkpointing.is_none(),
    );
    let app = harness.state();
    assert!(app.file.work_recovery_identity.is_some(), "{}", app.digest);
    assert_eq!(
        app.file.work_recovery_digest,
        Some(app.document.history_digest())
    );
    assert!(ketchup_model::persistence::work_recovery_path(&saved).exists());
}

/// An edit made while that checkpoint is still being written does not wait
/// for it (the frame after the Import waited 0.5 s); the frame checkpoints the
/// edit once the thread is done.
#[test]
fn an_edit_during_a_threaded_checkpoint_does_not_wait_for_it() {
    use super::work_recovery_activity::CheckpointTask;
    let directory = tempfile::tempdir().unwrap();
    let saved = directory.path().join("saved.ketchup");
    let mut harness = shell(KetchupApp::new());
    harness.step();
    let context = harness.ctx.clone();
    let app = harness.state_mut();
    assert!(app.save_document_to(&saved), "{}", app.digest);
    let pending = reviewed_tetrahedron(app, directory.path());
    app.file.activity.context = Some(context.clone());
    app.start_stl_import(pending);
    app.file.activity.context = None;
    publish_import(app, &context);
    // Holds the thread's result back until the edit returned, as a 62 MB
    // write would; an edit that waited for it finds it delivered.
    let task = app
        .file
        .activity
        .checkpointing
        .take()
        .expect("the checkpoint is written on a thread");
    let (sender, receiver) = std::sync::mpsc::channel();
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let held = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let still_held = held.clone();
    let thread = task.receiver;
    std::thread::spawn(move || {
        let written = thread.recv().unwrap();
        let _released: Result<(), std::sync::mpsc::RecvTimeoutError> =
            gate.recv_timeout(Duration::from_secs(30));
        still_held.store(false, std::sync::atomic::Ordering::SeqCst);
        sender.send(written).unwrap();
    });
    app.file.activity.checkpointing = Some(CheckpointTask {
        path: task.path,
        receiver,
    });
    assert!(app.create_box(), "{}", app.digest);
    assert!(
        held.load(std::sync::atomic::Ordering::SeqCst),
        "the edit waited for the checkpoint"
    );
    assert!(app.file.activity.checkpointing.is_some());
    release.send(()).unwrap();
    step_until(
        &mut harness,
        Duration::from_secs(60),
        "the edit was not checkpointed",
        |app| {
            app.file.activity.checkpointing.is_none()
                && app.file.work_recovery_digest == Some(app.document.history_digest())
        },
    );
    assert!(harness.state().file.work_recovery_identity.is_some());
}

/// An Undo while Import is verified makes the review stale, so nothing is
/// imported; a cancelled Import imports nothing either.
#[test]
fn an_stl_import_across_an_undo_or_cancelled_imports_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let mut harness = shell(KetchupApp::new());
    harness.step();
    let context = harness.ctx.clone();
    let app = harness.state_mut();
    assert!(app.create_box());
    let pending = reviewed_tetrahedron(app, directory.path());
    app.file.activity.context = Some(context.clone());
    app.start_stl_import(pending.clone());
    assert!(app.undo());
    let undone = app.document.history_digest();
    step_until(
        &mut harness,
        Duration::from_secs(60),
        "the STL import did not end",
        |app| app.file.activity.stl_importing.is_none(),
    );
    let app = harness.state_mut();
    assert_eq!(app.import_receipt_count(), 0);
    assert_eq!(app.document.history_digest(), undone);
    assert!(app.digest.contains("imported.stl"), "{}", app.digest);

    let pending = reviewed_tetrahedron(app, directory.path());
    app.file.activity.context = Some(context);
    app.start_stl_import(pending);
    app.cancel_stl_import();
    std::thread::sleep(Duration::from_millis(200));
    harness.step();
    assert_eq!(harness.state().import_receipt_count(), 0);
    assert_eq!(harness.state().document.history_digest(), undone);
}

/// An edit made while the review was prepared, as a client's is, makes it
/// stale: it is refused instead of opening a review of an older model.
#[test]
fn an_stl_review_prepared_across_an_edit_is_refused() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("edited.stl");
    std::fs::write(&path, TETRAHEDRON).unwrap();
    let mut harness = shell(KetchupApp::new());
    harness.step();
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let context = harness.ctx.clone();
    let snapshot = harness.state().document.current();
    harness
        .state_mut()
        .queue_stl_review(path.clone(), false, &context, move |path| {
            gate.recv_timeout(Duration::from_secs(10)).unwrap();
            let source = ImportSourcePlan::seal(
                ImportFormat::Stl,
                path.to_owned(),
                std::fs::read(path).unwrap(),
                ImportLengthUnit::Millimetre,
                &snapshot,
            );
            crate::app::stl_import_activity::review_stl_source(&snapshot, source)
        });
    assert!(harness.state_mut().create_box());
    release.send(()).unwrap();
    step_until(
        &mut harness,
        Duration::from_secs(60),
        "the STL review did not end",
        |app| app.file.activity.stl_reviewing.is_none(),
    );
    assert!(harness.state().modal.get::<PendingStlImport>().is_none());
    assert!(
        harness.state().digest.contains("edited.stl"),
        "{}",
        harness.state().digest
    );
}
