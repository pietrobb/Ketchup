//! Hovering, selecting, moving, rotating, scaling and filleting beside the
//! 750-part timber-frame house stays interactive: no pointer frame and no
//! release re-scans the whole house. The frames are timed in release, nightly.
use super::push_pull_house_tests::*;
use crate::tests::shell::step_until;
use crate::*;
use egui_kittest::Harness;
use ketchup_model::guide::Guide;
use std::time::{Duration, Instant};

const TOP: f64 = PULL_STEP_MM * PULL_STEPS as f64;
const DRAG_STEPS: usize = 6;

fn centre() -> Vec3 {
    (START + END) * 0.5
}

/// The house with a box drawn and pulled up beside it.
fn house_with_box() -> Harness<'static, KetchupApp> {
    let mut harness = harness(house());
    draw(&mut harness, false);
    pull(&mut harness, centre());
    harness
}

fn tool(harness: &mut Harness<'_, KetchupApp>, command: AppCommand) {
    harness.state_mut().dispatch_command(command);
    harness.step();
}

fn perf_frames_within_budget(what: &str, frames: &[Duration]) {
    let slowest = frames.iter().max().copied().unwrap_or_default();
    assert!(
        slowest < ketchup_test_env::perf_budget(FRAME_BUDGET),
        "slowest {what} frame {slowest:?}: {frames:?}"
    );
}

fn perf_release_within_budget(what: &str, release: Duration) {
    assert!(
        release < ketchup_test_env::perf_budget(RELEASE_BUDGET),
        "the {what} release froze the window for {release:?}"
    );
}

/// Waits for the commit, which the nightly perf tests hold to `COMMIT_BUDGET`.
fn perf_wait_for_commit(harness: &mut Harness<'_, KetchupApp>, revision: u64, what: &str) {
    step_until(
        harness,
        ketchup_test_env::perf_budget(COMMIT_BUDGET),
        &format!("{what} never committed"),
        |app| app.document_revision() != revision,
    );
    settle(harness);
}

/// Moves the pointer from `from` to `to` in `DRAG_STEPS` timed frames.
fn sweep(harness: &mut Harness<'_, KetchupApp>, from: Vec3, to: Vec3) -> (Pos2, Vec<Duration>) {
    let mut frames = Vec::new();
    let mut last = Pos2::ZERO;
    for step in 1..=DRAG_STEPS {
        let (screen, took) = move_to(
            harness,
            from + (to - from) * (step as f64 / DRAG_STEPS as f64),
        );
        frames.push(took);
        last = screen;
    }
    (last, frames)
}

/// Presses at `from`, drags to `to` and releases; every frame is timed.
fn perf_drag(harness: &mut Harness<'_, KetchupApp>, from: Vec3, to: Vec3, what: &str) {
    let revision = harness.state().document_revision();
    move_to(harness, from + Vec3::new(5.0, 5.0, 0.0));
    let (screen, _) = move_to(harness, from);
    let press = button(harness, screen, true);
    let (last, mut frames) = sweep(harness, from, to);
    frames.push(press);
    perf_frames_within_budget(what, &frames);
    perf_release_within_budget(what, button(harness, last, false));
    perf_wait_for_commit(harness, revision, what);
}

/// A click whose press and release are both timed frames.
fn perf_timed_click(harness: &mut Harness<'_, KetchupApp>, at: Vec3, what: &str) {
    let (screen, hover) = move_to(harness, at);
    let press = button(harness, screen, true);
    perf_frames_within_budget(what, &[hover, press]);
    perf_release_within_budget(what, button(harness, screen, false));
}

#[test]
#[ignore = "perf: release timing budget, runs nightly"]
fn perf_house_hovering_and_selecting_across_the_house_stays_interactive() {
    let _turn = one_at_a_time();
    perf_hovering_within_budget(harness(house()));
}

/// Every guide is painted and asked for the point under the pointer in each frame.
#[test]
#[ignore = "perf: release timing budget, runs nightly"]
fn perf_house_hovering_across_two_hundred_guides_stays_interactive() {
    let _turn = one_at_a_time();
    let mut harness = harness(house());
    let guides = (0..100_u32).flat_map(|index| {
        let away = f64::from(index) * 100.0;
        [
            ([away, 0.0, 0.0], [0.0, 1.0, 0.0]),
            ([0.0, away, 0.0], [1.0, 0.0, 0.0]),
        ]
        .map(|(through, along)| Guide::line(through, along).unwrap())
    });
    let guides = CanonicalCommand::SetGuides {
        guides: guides.collect(),
    };
    assert!((harness.state_mut()).commit_batch(&CommandBatch::new(vec![guides])));
    settle(&mut harness);
    assert_eq!(harness.state().shown_guides().len(), 200);
    perf_hovering_within_budget(harness);
}

fn perf_hovering_within_budget(mut harness: Harness<'_, KetchupApp>) {
    let rect = harness.state().camera.viewport_rect.unwrap();
    // Line looks for its ways from the point it has.
    for command in [AppCommand::Line, AppCommand::Select] {
        tool(&mut harness, command);
        if command == AppCommand::Line {
            let start = rect.lerp_inside(Vec2::new(0.2, 0.3));
            event(&mut harness, egui::Event::PointerMoved(start));
            button(&mut harness, start, true);
            button(&mut harness, start, false);
            assert!(harness.state().gesture.sketch.start.is_some());
        }
        let mut frames = Vec::new();
        for step in 0..=20 {
            let t = step as f32 / 20.0;
            let position = rect.lerp_inside(Vec2::new(0.25 + 0.5 * t, 0.3 + 0.4 * t));
            frames.push(event(&mut harness, egui::Event::PointerMoved(position)));
        }
        perf_frames_within_budget("hover", &frames);
    }
    let centre = rect.center();
    event(&mut harness, egui::Event::PointerMoved(centre));
    let press = button(&mut harness, centre, true);
    perf_frames_within_budget("select", &[press]);
    perf_release_within_budget("select", button(&mut harness, centre, false));
    // Among guides this near each other the click picks one of them.
    let app = harness.state();
    assert!(
        !app.selection.occurrences.is_empty() || app.picked_guide().is_some(),
        "the click selected no part of the house"
    );
}

#[test]
#[ignore = "perf: release timing budget, runs nightly"]
fn perf_house_moving_a_box_beside_the_house_stays_interactive() {
    let _turn = one_at_a_time();
    let mut harness = house_with_box();
    tool(&mut harness, AppCommand::Move);
    let top = centre() + Vec3::new(0.0, 0.0, TOP);
    perf_drag(&mut harness, top, top + Vec3::new(400.0, 0.0, 0.0), "Move");
}

#[test]
#[ignore = "perf: release timing budget, runs nightly"]
fn perf_house_scaling_a_box_beside_the_house_stays_interactive() {
    let _turn = one_at_a_time();
    let mut harness = house_with_box();
    let corner = Vec3::new(END.x, END.y, TOP);
    click(&mut harness, centre() + Vec3::new(0.0, 0.0, TOP));
    tool(&mut harness, AppCommand::Scale);
    let revision = harness.state().document_revision();
    let (screen, hover) = move_to(&mut harness, corner);
    let press = button(&mut harness, screen, true);
    let (last, mut frames) = sweep(&mut harness, corner, corner + (corner - centre()) * 0.5);
    frames.extend([hover, press]);
    perf_frames_within_budget("Scale", &frames);
    perf_release_within_budget("Scale", button(&mut harness, last, false));
    perf_wait_for_commit(&mut harness, revision, "Scale");
}

#[test]
#[ignore = "perf: release timing budget, runs nightly"]
fn perf_house_rotating_a_box_beside_the_house_stays_interactive() {
    let _turn = one_at_a_time();
    let mut harness = house_with_box();
    tool(&mut harness, AppCommand::Rotate);
    let pivot = centre() + Vec3::new(0.0, 0.0, TOP);
    let revision = harness.state().document_revision();
    perf_timed_click(&mut harness, pivot, "Rotate pivot");
    let reference = pivot + Vec3::new(300.0, 0.0, 0.0);
    perf_timed_click(&mut harness, reference, "Rotate reference");
    let (last, frames) = sweep(&mut harness, reference, pivot + Vec3::new(0.0, 300.0, 0.0));
    perf_frames_within_budget("Rotate", &frames);
    let press = button(&mut harness, last, true);
    perf_frames_within_budget("Rotate", &[press]);
    perf_release_within_budget("Rotate", button(&mut harness, last, false));
    perf_wait_for_commit(&mut harness, revision, "Rotate");
}

#[test]
#[ignore = "perf: release timing budget, runs nightly"]
fn perf_house_filleting_a_box_edge_beside_the_house_stays_interactive() {
    let _turn = one_at_a_time();
    let mut harness = house_with_box();
    let revision = harness.state().document_revision();
    let started = Instant::now();
    tool(&mut harness, AppCommand::Fillet);
    perf_release_within_budget("Fillet start", started.elapsed());
    let edge = Vec3::new(START.x, centre().y, TOP);
    perf_timed_click(&mut harness, edge, "edge pick");
    let (_, frames) = sweep(&mut harness, edge, Vec3::new(START.x, END.y, TOP));
    perf_frames_within_budget("next edge", &frames);
    assert!(
        harness
            .state()
            .tool_preview
            .get::<GeneralFinishPreview>()
            .is_some(),
        "the clicked edge gave no Fillet preview: {}",
        harness.state().digest
    );
    harness.state_mut().value_box.input = "20".to_owned();
    // What Enter in the focused value box does.
    let started = Instant::now();
    let applied = harness.state_mut().apply_value_input();
    assert!(
        applied || harness.state().confirmation_running(),
        "{}",
        harness.state().digest
    );
    harness.step();
    perf_release_within_budget("Fillet confirm", started.elapsed());
    perf_wait_for_commit(&mut harness, revision, "Fillet");
}

/// The exact solid of a pushed face of the house is shown by the GPU scene: neither the drag,
/// nor the frame that first draws the solid, nor turning the view around it is slow.
#[test]
#[ignore = "perf: release timing budget, runs nightly"]
fn perf_house_previewing_a_pushed_face_of_the_house_stays_interactive() {
    let _turn = one_at_a_time();
    let mut harness = harness(house());
    tool(&mut harness, AppCommand::PushPull);
    let centre = harness.state().camera.viewport_rect.unwrap().center();
    event(&mut harness, egui::Event::PointerMoved(centre));
    button(&mut harness, centre, true);
    button(&mut harness, centre, false);
    assert!(harness.state().push_pull_click_anchor_active());
    let before = harness.state().canonical_digest();
    let drag = (1..=DRAG_STEPS)
        .map(|step| {
            let to = centre + Vec2::new(0.0, 4.0 * step as f32);
            event(&mut harness, egui::Event::PointerMoved(to))
        })
        .collect::<Vec<_>>();
    perf_frames_within_budget("dragged face", &drag);
    assert!(
        harness.state().previews_face_offset(),
        "{}",
        harness.state().digest
    );

    // The frame that draws the solid is the one after it is there.
    step_until(&mut harness, PATIENCE, "the moved face", |app| {
        app.live_preview_solid().is_some()
    });
    let frame = Instant::now();
    harness.step();
    perf_frames_within_budget("first solid", &[frame.elapsed()]);
    let turned = (0..DRAG_STEPS)
        .map(|_| {
            harness.state_mut().camera.yaw += 0.02;
            let frame = Instant::now();
            harness.step();
            frame.elapsed()
        })
        .collect::<Vec<_>>();
    perf_frames_within_budget("turned view of the solid", &turned);
    assert_eq!(harness.state().canonical_digest(), before);
}
