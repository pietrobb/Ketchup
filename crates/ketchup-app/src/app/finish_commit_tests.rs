//! Sweep and Loft ask the exact worker before they commit.
use crate::*;
use ketchup_model::document::ProfileSegment;

fn app_with_worker() -> KetchupApp {
    let mut app = KetchupApp::new();
    app.connect_exact_worker(crate::tests::exact_worker_executable())
        .unwrap();
    app
}

/// Presses Enter over the open preview, which the kernel cannot build: nothing is stored, the
/// window says why in the user's words and the preview waits.
fn assert_refused(app: &mut KetchupApp, confirm: fn(&mut KetchupApp) -> bool, said: &str) {
    let before = (app.canonical_digest(), app.undo_step_count());
    assert!(!confirm(app) && !app.wait_for_confirmation());
    assert_eq!((app.canonical_digest(), app.undo_step_count()), before);
    assert!(app.digest.contains(said), "{}", app.digest);
}

/// A 20 mm square drawn to follow a path with one bend of `radius_mm`, with Sweep started.
fn bent_sweep(radius_mm: f64) -> KetchupApp {
    let mut app = app_with_worker();
    assert!(app.create_sweep_inputs(
        vec![[-10.0, -10.0], [10.0, -10.0], [10.0, 10.0], [-10.0, 10.0]],
        [0.0, 0.0],
        [0.0, 125.0],
    ));
    let source = app.sweep_source_plan().unwrap();
    let line = |start_mm, end_mm| ProfileSegment::Line { start_mm, end_mm };
    let corner = [radius_mm, 50.0 + radius_mm];
    let segments = vec![
        line([0.0, 0.0], [0.0, 50.0]),
        ProfileSegment::CircularArc {
            start_mm: [0.0, 50.0],
            end_mm: corner,
            center_mm: [radius_mm, 50.0],
            clockwise: true,
        },
        line(corner, [corner[0] + 50.0, corner[1]]),
    ];
    let path = CommandBatch::new(vec![
        CanonicalCommand::DeleteFeature {
            id: source.path_feature_id,
        },
        CanonicalCommand::CreateFeature {
            id: FeatureId(900),
            definition_id: source.definition_id,
            name: "Bent path".into(),
            kind: FeatureKind::Profile {
                segments,
                closed: false,
            },
        },
    ]);
    app.document.apply_batch(&path).unwrap();
    app.dispatch_command(AppCommand::Sweep);
    assert!(app.sweep_preview_is_current());
    app
}

#[test]
fn a_sweep_around_a_bend_too_tight_commits_nothing_and_says_why() {
    let mut tight = bent_sweep(3.0);
    assert_refused(
        &mut tight,
        KetchupApp::confirm_sweep_preview,
        "a bend may be too tight",
    );
    assert!(tight.sweep_preview_is_current());

    let mut wide = bent_sweep(20.0);
    let committed = wide.confirm_sweep_preview() || wide.wait_for_confirmation();
    assert!(committed, "{}", wide.digest);
    assert!(wide.latest_sweep_parameters().is_some());
    assert!(!wide.sweep_preview_is_current());
}

#[test]
fn a_loft_that_makes_no_solid_commits_nothing_and_says_why() {
    let channel = [
        [-20.0, -20.0],
        [20.0, -20.0],
        [20.0, 20.0],
        [15.0, 20.0],
        [15.0, -15.0],
        [-15.0, -15.0],
        [-15.0, 20.0],
        [-20.0, 20.0],
    ];
    let turned = channel.map(|[x, y]| [-x, -y]);
    let loft = |second: [[f64; 2]; 8]| {
        let mut app = app_with_worker();
        assert!(app.create_loft_inputs(vec![(channel.to_vec(), 0.0), (second.to_vec(), 0.1)]));
        app.dispatch_command(AppCommand::Loft);
        assert!(app.loft_preview_is_current());
        app
    };
    let mut crossed = loft(turned);
    assert_refused(
        &mut crossed,
        KetchupApp::confirm_loft_preview,
        "cannot be joined into a solid",
    );
    assert!(crossed.loft_preview_is_current());

    let mut straight = loft(channel);
    let committed = straight.confirm_loft_preview() || straight.wait_for_confirmation();
    assert!(committed, "{}", straight.digest);
    assert!(straight.latest_loft_parameters().is_some());
    assert!(!straight.loft_preview_is_current());
}
