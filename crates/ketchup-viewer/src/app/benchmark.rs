//! `ketchup-viewer --benchmark <file>`: how fast this machine's Viewer opens
//! a package, draws it while orbiting, picks a component and switches scenes,
//! measured without a window on the GPU the window would use (V9). Peak
//! memory is read from outside the process by
//! `scripts/windows/benchmark-viewer.ps1`.

use super::ViewerApp;
use crate::{
    camera::Camera,
    gpu::{MeshRenderer, RenderTarget, RenderView},
};
use ketchup_rejection::{Rejection, RejectionPhase};
use num_traits::ToPrimitive;
use std::{
    path::Path,
    time::{Duration, Instant},
};

/// Pointer pixels the camera turns per frame, a steady drag.
const ORBIT_PX_PER_FRAME: f32 = 4.0;
/// Pick positions per axis over the view, in device coordinates.
const PICKS: [f32; 9] = [-0.8, -0.6, -0.4, -0.2, 0.0, 0.2, 0.4, 0.6, 0.8];
/// CPU kept busy just before the picks are timed. The orbit before them
/// mostly waits for the GPU, and a processor that idled meanwhile (macOS
/// on Apple silicon) picked up to 8× slower until it clocked up again.
const PICK_WARM_UP: Duration = Duration::from_millis(300);

/// What one run measured; every duration waits until the GPU finished.
/// Frames are drawn offscreen, without present, vsync, compositor or the
/// user interface, so a window draws fewer per second.
#[derive(Debug)]
pub struct Benchmark {
    pub package_bytes: u64,
    pub components: usize,
    pub scenes: usize,
    /// Reading and checking the file as the Open button does, without the GPU.
    pub open: Duration,
    pub upload: Duration,
    pub size: [u32; 2],
    /// The first orbit frame, which also warms the pipeline and shaders up.
    pub first_frame: Duration,
    /// Orbit frames after the first; median, 95th percentile and worst are
    /// taken over them.
    pub frames: usize,
    pub frame_median: Duration,
    pub frame_p95: Duration,
    pub frame_worst: Duration,
    /// How long the CPU was kept busy right before the picks were timed;
    /// reports without this line were measured without the warm-up.
    pub pick_warm_up: Duration,
    /// Pick positions that hit a component; misses return at once and are
    /// not timed.
    pub picks: usize,
    /// Median and 95th percentile of the picks that hit; `None` when none did.
    pub pick_median: Option<Duration>,
    pub pick_p95: Option<Duration>,
    /// Median and slowest switch to a saved scene with its first frame;
    /// `None` without scenes.
    pub scene_median: Option<Duration>,
    pub scene_worst: Option<Duration>,
}

impl Benchmark {
    /// Orbit frames per second from the median frame.
    pub fn fps(&self) -> f64 {
        1.0 / self.frame_median.as_secs_f64().max(f64::MIN_POSITIVE)
    }

    /// One measurement per line, for people and the benchmark script.
    pub fn report(&self) -> String {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        let mut text = String::new();
        let mut line = |args: std::fmt::Arguments<'_>| {
            text.push_str(&std::fmt::format(args));
            text.push('\n');
        };
        line(format_args!(
            "package: {} bytes, {} components, {} scenes",
            self.package_bytes, self.components, self.scenes
        ));
        line(format_args!("open: {:.1} ms", ms(self.open)));
        line(format_args!("GPU upload: {:.1} ms", ms(self.upload)));
        line(format_args!("first frame: {:.1} ms", ms(self.first_frame)));
        line(format_args!(
            "orbit, offscreen: {:.1} fps at {}x{} ({} frames after the first, median {:.2} ms, p95 {:.2} ms, worst {:.2} ms)",
            self.fps(),
            self.size[0],
            self.size[1],
            self.frames,
            ms(self.frame_median),
            ms(self.frame_p95),
            ms(self.frame_worst)
        ));
        line(format_args!(
            "pick warm-up: {:.0} ms of busy CPU before the picks",
            ms(self.pick_warm_up)
        ));
        match (self.pick_median, self.pick_p95) {
            (Some(median), Some(p95)) => line(format_args!(
                "pick: median {:.3} ms, p95 {:.3} ms ({} of {} positions hit)",
                ms(median),
                ms(p95),
                self.picks,
                PICKS.len() * PICKS.len()
            )),
            _ => line(format_args!("pick: no position hit a component")),
        }
        match (self.scene_median, self.scene_worst) {
            (Some(median), Some(worst)) => line(format_args!(
                "scene switch: median {:.1} ms, worst {:.1} ms ({} scenes)",
                ms(median),
                ms(worst),
                self.scenes
            )),
            _ => line(format_args!("scene switch: no scenes")),
        }
        text
    }
}

/// Open `path`, upload it and draw `frames` orbit frames of `size` pixels on
/// `device`, then pick over the view and switch to every saved scene.
pub fn run(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    path: &Path,
    size: [u32; 2],
    frames: usize,
) -> Result<Benchmark, Rejection> {
    let package_bytes = std::fs::metadata(path)
        .map_err(|error| super::file_error(path, error))?
        .len();
    let mut app = ViewerApp::new(None);
    let started = Instant::now();
    app.open_path(path)?;
    let open = started.elapsed();
    let Some(model) = &app.model else {
        return Err(
            Rejection::new("viewer.benchmark.package", RejectionPhase::Request)
                .target(path.display().to_string())
                .reason("A comments file names a package; the benchmark needs the package itself.")
                .fix_hint("Benchmark the .ketchup-view file."),
        );
    };
    let started = Instant::now();
    let renderer = MeshRenderer::new(device, model)?;
    finish(device)?;
    let upload = started.elapsed();
    let target = RenderTarget::new(device, size);
    let mut camera = app.camera.clone().unwrap_or_else(|| Camera::fit(model));
    let mut frame_times = Vec::with_capacity(frames.max(1) + 1);
    for _ in 0..=frames.max(1) {
        camera.orbit([ORBIT_PX_PER_FRAME, 0.0]);
        let started = Instant::now();
        renderer.render(device, queue, &target, &camera, &view(&app));
        finish(device)?;
        frame_times.push(started.elapsed());
    }
    let first_frame = frame_times.remove(0);
    let aspect = size[0].to_f32().expect("view width") / size[1].max(1).to_f32().expect("height");
    let pick_warm_up = warm_up(PICK_WARM_UP);
    let mut pick_times = Vec::with_capacity(PICKS.len() * PICKS.len());
    for x in PICKS {
        for y in PICKS {
            let started = Instant::now();
            let hit = camera.pick(model, [x, y], aspect, &app.visible, app.section.as_ref());
            let took = started.elapsed();
            if std::hint::black_box(hit).is_some() {
                pick_times.push(took);
            }
        }
    }
    pick_times.sort_unstable();
    let components = model.manifest().occurrences.len();
    let scenes = model.manifest().scenes.len();
    let mut scene_times = Vec::with_capacity(scenes);
    for index in 0..scenes {
        let started = Instant::now();
        app.activate_scene(index)?;
        let camera = app.camera.clone().expect("a scene shows its camera");
        renderer.render(device, queue, &target, &camera, &view(&app));
        finish(device)?;
        scene_times.push(started.elapsed());
    }
    frame_times.sort_unstable();
    scene_times.sort_unstable();
    Ok(Benchmark {
        package_bytes,
        components,
        scenes,
        open,
        upload,
        size,
        first_frame,
        frames: frame_times.len(),
        frame_median: median(&frame_times).expect("at least one frame after the first"),
        frame_p95: p95(&frame_times).expect("at least one frame after the first"),
        frame_worst: frame_times
            .iter()
            .copied()
            .fold(Duration::ZERO, Duration::max),
        pick_warm_up,
        picks: pick_times.len(),
        pick_median: median(&pick_times),
        pick_p95: p95(&pick_times),
        scene_median: median(&scene_times),
        scene_worst: scene_times.last().copied(),
    })
}

/// The frame as the window would draw it now.
fn view(app: &ViewerApp) -> RenderView<'_> {
    RenderView {
        selected: app.selected,
        visible: &app.visible,
        style: &app.style,
        section: app.section.as_ref(),
        guides: app.guides,
    }
}

/// Wait until the GPU finished everything submitted.
fn finish(device: &wgpu::Device) -> Result<(), Rejection> {
    device
        .poll(wgpu::PollType::Wait)
        .map(drop)
        .map_err(|error| {
            Rejection::new("viewer.benchmark.gpu", RejectionPhase::Io)
                .reason("The GPU did not finish the benchmark frame.")
                .fix_hint("Retry; if it persists, update the graphics driver.")
                .caused_by(error)
        })
}

/// Keep this thread's core busy for at least `busy`, so it runs at full
/// clock when what follows is timed; returns how long it was busy.
fn warm_up(busy: Duration) -> Duration {
    let started = Instant::now();
    while started.elapsed() < busy {
        std::hint::spin_loop();
    }
    started.elapsed()
}

/// The middle of sorted `times`; `None` when there are none.
fn median(times: &[Duration]) -> Option<Duration> {
    times.get(times.len() / 2).copied()
}

/// The time 95 % of sorted `times` do not exceed (nearest rank); `None`
/// when there are none.
fn p95(times: &[Duration]) -> Option<Duration> {
    let rank = (times.len() * 95).div_ceil(100);
    times.get(rank.checked_sub(1)?).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn kitchen() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../viewer/samples/kitchen.ketchup-view")
    }

    #[test]
    fn benchmark_of_the_kitchen_sample_times_open_upload_orbit_pick_and_scenes() {
        let (device, queue) = ketchup_test_gpu::gpu_device();
        let path = kitchen();
        let result = run(&device, &queue, &path, [320, 240], 8).expect("benchmark");
        let bytes = std::fs::metadata(&path).expect("sample").len();
        assert_eq!(result.package_bytes, bytes);
        assert_eq!((result.components, result.scenes), (24, 1));
        assert_eq!((result.size, result.frames), ([320, 240], 8));
        // The first frame warms the pipeline up and is reported on its own;
        // median and worst come from the frames after it.
        assert!(result.first_frame > Duration::ZERO);
        assert!(result.frame_median <= result.frame_p95 && result.frame_p95 <= result.frame_worst);
        assert!(result.pick_median <= result.pick_p95);
        assert!(result.scene_median.is_some() && result.scene_median <= result.scene_worst);
        // Only pick positions that hit a component count: the kitchen fills
        // the middle of the view, so some do, and misses are not timed.
        assert!(result.picks > 0 && result.picks <= PICKS.len() * PICKS.len());
        assert!(result.pick_median.is_some());
        // The picks are timed after the CPU was kept busy, and the report
        // says so, to tell its numbers from reports measured without it.
        assert!(result.pick_warm_up >= PICK_WARM_UP);
        assert!(result.fps().is_finite() && result.fps() > 0.0);
        assert!(
            result.scene_worst.is_some(),
            "the sample's scene was switched to"
        );
        let report = result.report();
        for line in [
            "package",
            "open",
            "GPU upload",
            "first frame",
            "offscreen",
            "p95",
            "pick warm-up: 300 ms",
            "pick: median",
            "scene switch: median",
        ] {
            assert!(report.contains(line), "report names {line}:\n{report}");
        }
    }

    #[test]
    fn p95_is_the_nearest_rank_of_the_sorted_times() {
        let times: Vec<_> = (1..=300).map(Duration::from_millis).collect();
        assert_eq!(p95(&times), Some(Duration::from_millis(285)));
        assert_eq!(p95(&times[..1]), Some(Duration::from_millis(1)));
        assert_eq!(p95(&[]), None);
    }

    #[test]
    fn a_missing_package_is_refused_as_the_open_button_refuses_it() {
        let (device, queue) = ketchup_test_gpu::gpu_device();
        let missing = kitchen().with_file_name("no-such-model.ketchup-view");
        let error =
            run(&device, &queue, &missing, [64, 64], 1).expect_err("a missing file is refused");
        assert_eq!(error.code(), "viewer.file.open");
    }
}
