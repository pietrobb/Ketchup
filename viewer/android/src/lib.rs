//! Android entry point of the Kečup Viewer: opens packages and comment files
//! other apps hand over or the customer picks, and the package placed in the
//! app's external data directory by the development install.
// An error is carried, never dropped (review 2026-11-02 TST-121).
#![deny(clippy::map_err_ignore)]

#[cfg(any(test, target_os = "android"))]
mod benchmark;
#[cfg(target_os = "android")]
mod files;
#[cfg(any(test, target_os = "android"))]
mod replace;
#[cfg(all(target_os = "android", feature = "ui-probe"))]
mod ui_probe;

/// Called by android-activity when the app starts.
#[cfg(target_os = "android")]
#[allow(unsafe_code)] // android-activity resolves this unique Rust-ABI entry point.
#[unsafe(no_mangle)]
fn android_main(android_app: android_activity::AndroidApp) {
    // Android discards stdout/stderr; logcat is the only place errors show.
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("KetchupViewer"),
    );
    std::panic::set_hook(Box::new(|info| log::error!("{info}")));
    let path = android_app
        .external_data_path()
        .map(|path| path.join("model.ketchup-view"));
    // Private storage, kept while the app is installed.
    let session_dir = android_app.internal_data_path();
    let settings = session_dir
        .as_ref()
        .map(|dir| dir.join("viewer-settings.txt"));
    let preferences = settings
        .as_deref()
        .map(ketchup_viewer::preferences::Preferences::load)
        .unwrap_or_default();
    let mut options = eframe::NativeOptions {
        android_app: Some(android_app.clone()),
        renderer: eframe::Renderer::Wgpu,
        run_and_return: false,
        ..Default::default()
    };
    let defaults = eframe::egui_wgpu::WgpuSetupCreateNew::default();
    let setup = eframe::egui_wgpu::WgpuSetupCreateNew {
        instance_descriptor: eframe::wgpu::InstanceDescriptor {
            backends: backend(),
            ..defaults.instance_descriptor.clone()
        },
        // Phone GPUs often allow less than wgpu's desktop defaults (e.g. 16 KiB
        // uniform buffers); the Viewer fits within what the device reports.
        device_descriptor: std::sync::Arc::new(|adapter| eframe::wgpu::DeviceDescriptor {
            label: Some("Kečup Viewer device"),
            required_limits: adapter.limits(),
            ..Default::default()
        }),
        ..defaults
    };
    options.wgpu_options.wgpu_setup = eframe::egui_wgpu::WgpuSetup::CreateNew(setup);
    let result = eframe::run_native(
        "Kečup Viewer",
        options,
        Box::new(move |cc| {
            if let (Some(request), Some(render)) = (
                path.as_deref()
                    .and_then(|path| path.parent())
                    .and_then(benchmark::request),
                &cc.wgpu_render_state,
            ) {
                let info = render.adapter.get_info();
                let gpu = format!("{} ({:?})", info.name, info.backend);
                run_benchmark(&request, &gpu, &render.device, &render.queue);
            }
            let mut app = ketchup_viewer::app::ViewerApp::new(cc.wgpu_render_state.clone())
                .with_host_sharing()
                .with_preferences(preferences);
            // What the customer had open when Android ended the process,
            // else the development install's package, read apart from the
            // frame: it may be a package of ~268 MB.
            let opening =
                ketchup_viewer::app::StartupOpen::start(&mut app, session_dir.clone(), path);
            files::repaint_on_results(android_app.clone(), cc.egui_ctx.clone());
            #[cfg(feature = "ui-probe")]
            let probe = android_app
                .external_data_path()
                .map(|dir| ui_probe::UiProbe::new(&dir));
            Ok(Box::new(AndroidViewer {
                app,
                files: files::Files::new(android_app.clone()),
                android_app,
                measured_for: None,
                bars: [0; 4],
                keyboard: 0,
                opening: Some(opening),
                recovering: None,
                session_dir,
                session: None,
                settings,
                #[cfg(feature = "ui-probe")]
                probe,
            }))
        }),
    );
    if let Err(error) = result {
        log::error!("Kečup Viewer Android startup failed: {error}");
    }
}

/// Frames orbited and their size, as `ketchup-viewer --benchmark` on Windows.
#[cfg(target_os = "android")]
const BENCHMARK_FRAMES: usize = 300;
#[cfg(target_os = "android")]
const BENCHMARK_SIZE: [u32; 2] = [1600, 900];

/// Measure the requested package on the window's GPU, write the report
/// beside it and drop the request; the start then continues as usual.
#[cfg(target_os = "android")]
fn run_benchmark(
    request: &std::path::Path,
    gpu: &str,
    device: &eframe::wgpu::Device,
    queue: &eframe::wgpu::Queue,
) {
    let measured = match ketchup_viewer::app::benchmark::run(
        device,
        queue,
        request,
        BENCHMARK_SIZE,
        BENCHMARK_FRAMES,
    ) {
        Ok(result) => {
            let peak = std::fs::read_to_string("/proc/self/status")
                .ok()
                .and_then(|status| benchmark::peak_memory_bytes(&status));
            benchmark::report_with_peak(&result.report(), peak)
        }
        Err(error) => format!("{error}; {}\n", error.fix_hint_text()),
    };
    let report = format!(
        "Ketchup Viewer {} on {gpu}\n{measured}",
        env!("CARGO_PKG_VERSION")
    );
    for line in report.lines() {
        log::info!("benchmark {line}");
    }
    if let Err(error) = std::fs::write(benchmark::report_path(request), &report) {
        log::error!("Writing the benchmark report failed: {error}");
    }
    if let Err(error) = std::fs::remove_file(request) {
        log::error!("Removing the benchmark request failed: {error}");
    }
}

/// The Viewer with Android's file traffic, kept out of the status bar,
/// gesture bar, camera cutout and on-screen keyboard: apps targeting
/// Android 15+ are drawn edge to edge, under all of them, and a
/// NativeActivity window does not shrink for the keyboard, which would
/// otherwise cover the comment being typed.
#[cfg(target_os = "android")]
struct AndroidViewer {
    app: ketchup_viewer::app::ViewerApp,
    files: files::Files,
    android_app: android_activity::AndroidApp,
    /// Screen size the bar insets were read for; rotation reads them again.
    measured_for: Option<eframe::egui::Vec2>,
    /// System bar and cutout insets in pixels as [left, top, right, bottom].
    bars: [i32; 4],
    /// Height of the on-screen keyboard in pixels, 0 when closed.
    keyboard: i32,
    /// The model the start opens, being read; files wait until it is shown.
    opening: Option<ketchup_viewer::app::StartupOpen>,
    /// The cut-off saves being put back after the opening; files wait for it.
    recovering: Option<files::Recovery>,
    /// Private storage, until the kept session is read.
    session_dir: Option<std::path::PathBuf>,
    /// Keeps the opened package and its comments for the next start.
    session: Option<ketchup_viewer::app::SessionKeeper>,
    /// The Viewer settings file in private storage.
    settings: Option<std::path::PathBuf>,
    #[cfg(feature = "ui-probe")]
    probe: Option<ui_probe::UiProbe>,
}

#[cfg(target_os = "android")]
impl AndroidViewer {
    /// Reports the cut-off saves once they are put back.
    fn finish_recovery(&mut self) {
        if let Some(recovery) = self.recovering.take_if(|recovery| recovery.is_finished()) {
            self.files.finish_recovery(&mut self.app, recovery);
        }
    }

    /// Shows the start's model once it is read; then the cut-off saves are
    /// undone, so what they report is not cleared by the opening.
    fn finish_opening(&mut self) {
        let Some(opening) = self.opening.take_if(|opening| opening.is_finished()) else {
            return;
        };
        let (session, failures) = opening.finish(&mut self.app);
        for error in failures {
            log::error!("{error}");
        }
        if let (Some(_), Some([components, scenes, comments])) = (session, self.app.opened_counts())
        {
            log::info!(
                "Opened the kept session: {components} components, {scenes} scenes, {comments} comments, unsaved {}",
                self.app.has_unsaved_comments()
            );
        }
        self.recovering = Some(self.files.start_recovery());
        self.session = self
            .session_dir
            .take()
            .map(|dir| ketchup_viewer::app::SessionKeeper::new(dir, session));
    }

    /// Lays out the Viewer; a `ui-probe` build then writes what it laid out
    /// for the step script.
    fn show_app(&mut self, ctx: &eframe::egui::Context, frame: &mut eframe::Frame) {
        #[cfg(feature = "ui-probe")]
        ui_probe::UiProbe::begin(ctx);
        eframe::App::update(&mut self.app, ctx, frame);
        #[cfg(feature = "ui-probe")]
        if let Some(probe) = &mut self.probe {
            probe.write(ctx, &self.app);
        }
    }
}

#[cfg(target_os = "android")]
impl eframe::App for AndroidViewer {
    fn update(&mut self, ctx: &eframe::egui::Context, frame: &mut eframe::Frame) {
        use eframe::egui;
        let (screen, pixels_per_point) =
            ctx.input(|input| (input.screen_rect().size(), input.pixels_per_point()));
        let typing = ctx.wants_keyboard_input();
        let measured = self.measured_for == Some(screen);
        if !measured || typing || self.keyboard > 0 {
            match system_insets(&self.android_app) {
                Ok((bars, keyboard)) => {
                    // Insets arrive once the window is laid out; keep asking until then.
                    if !measured && (bars != [0; 4] || ctx.cumulative_frame_nr() > 60) {
                        log::info!("System bar insets {bars:?} px for screen {screen:?} pt");
                        self.measured_for = Some(screen);
                    }
                    if typing && self.keyboard > 0 && keyboard == 0 {
                        // Closed with Back: release the field so a tap opens it again.
                        ctx.memory_mut(|memory| memory.stop_text_input());
                    }
                    self.bars = bars;
                    self.keyboard = keyboard;
                }
                Err(error) => {
                    if !measured {
                        log::error!("Reading the system bar insets failed: {error}");
                        self.measured_for = Some(screen);
                    }
                }
            }
        }
        // The keyboard slides in after the field is focused; follow it.
        if typing || self.keyboard > 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let mut insets = self.bars;
        insets[3] = insets[3].max(self.keyboard);
        let [left, top, right, bottom] = insets.map(|px| px.max(0) as f32 / pixels_per_point);
        let frame_fill = egui::Frame::NONE.fill(ctx.style().visuals.panel_fill);
        if top > 0.0 {
            egui::TopBottomPanel::top("safe_area_top")
                .exact_height(top)
                .frame(frame_fill)
                .show_separator_line(false)
                .show(ctx, |_| {});
        }
        if bottom > 0.0 {
            egui::TopBottomPanel::bottom("safe_area_bottom")
                .exact_height(bottom)
                .frame(frame_fill)
                .show_separator_line(false)
                .show(ctx, |_| {});
        }
        if left > 0.0 {
            egui::SidePanel::left("safe_area_left")
                .exact_width(left)
                .resizable(false)
                .frame(frame_fill)
                .show_separator_line(false)
                .show(ctx, |_| {});
        }
        if right > 0.0 {
            egui::SidePanel::right("safe_area_right")
                .exact_width(right)
                .resizable(false)
                .frame(frame_fill)
                .show_separator_line(false)
                .show(ctx, |_| {});
        }
        self.finish_opening();
        self.finish_recovery();
        if self.opening.is_some() || self.recovering.is_some() {
            self.show_app(ctx, frame);
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        self.files.receive(&mut self.app);
        self.show_app(ctx, frame);
        for request in self.app.take_file_requests() {
            if let Err(error) = self.files.request(&mut self.app, request) {
                log::error!("{error}");
                self.app.report(error);
            }
        }
        // Back with nothing open leaves as other apps do; the activity
        // stays, so the next start shows the same model at once.
        if self.app.take_leave_request() {
            log::info!("Back: leaving to the background");
            let left = files::with_activity(&self.android_app, |env, activity| {
                use jni::{jni_sig, jni_str};
                env.call_method(activity, jni_str!("leave"), jni_sig!("()V"), &[])
                    .map(drop)
            });
            if let Err(error) = left {
                log::error!("Leaving to the background failed: {error}");
            }
        }
        if let (Some(preferences), Some(path)) =
            (self.app.take_changed_preferences(), &self.settings)
            && let Err(error) = preferences.save(path)
        {
            log::error!("{error}");
            self.app.report(error);
        }
        // Android may end the process whenever the app is in the background:
        // keep every change to the package or its comments as it happens.
        // A package is written on a thread of its own (VW-10); its comments
        // follow on a later frame.
        if let Some(session) = &mut self.session {
            if let Err(error) = session.keep(&mut self.app) {
                log::error!("{error}");
            }
            if session.writing() {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        // The picker's answer comes back with the activity, not as input.
        if self.files.waiting {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }
}

/// Vulkan, unless the only Vulkan driver is the emulator's gfxstream, which
/// crashes inside vkQueueSubmit; then OpenGL ES. A window can carry only one
/// API's surface, so the choice is made before the window surface exists.
#[cfg(target_os = "android")]
fn backend() -> eframe::wgpu::Backends {
    use eframe::wgpu;
    let probe = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        flags: wgpu::InstanceFlags::empty(),
        ..Default::default()
    });
    let usable_vulkan = probe
        .enumerate_adapters(wgpu::Backends::VULKAN)
        .iter()
        .any(|adapter| adapter.get_info().driver != "gfxstream");
    let chosen = if usable_vulkan {
        wgpu::Backends::VULKAN
    } else {
        wgpu::Backends::GL
    };
    log::info!("GPU backend: {chosen:?}");
    chosen
}

/// System bar and display cutout insets in pixels as [left, top, right, bottom],
/// and the on-screen keyboard height in pixels. Below Android 15 the window is
/// neither drawn under the bars nor covered by the keyboard, so all are zero.
#[cfg(target_os = "android")]
fn system_insets(
    android_app: &android_activity::AndroidApp,
) -> Result<([i32; 4], i32), jni::errors::Error> {
    use jni::{jni_sig, jni_str};
    files::with_activity(android_app, |env, activity| {
        let sdk = env
            .get_static_field(
                jni_str!("android/os/Build$VERSION"),
                jni_str!("SDK_INT"),
                jni_sig!("I"),
            )?
            .i()?;
        if sdk < 35 {
            return Ok(([0; 4], 0));
        }
        let window = env
            .call_method(
                activity,
                jni_str!("getWindow"),
                jni_sig!("()Landroid/view/Window;"),
                &[],
            )?
            .l()?;
        let decor = env
            .call_method(
                &window,
                jni_str!("getDecorView"),
                jni_sig!("()Landroid/view/View;"),
                &[],
            )?
            .l()?;
        let insets = env
            .call_method(
                &decor,
                jni_str!("getRootWindowInsets"),
                jni_sig!("()Landroid/view/WindowInsets;"),
                &[],
            )?
            .l()?;
        if insets.is_null() {
            return Ok(([0; 4], 0));
        }
        let mut kind = |names: &[&jni::strings::JNIStr]| -> jni::errors::Result<i32> {
            let mut kind = 0;
            for name in names {
                kind |= env
                    .call_static_method(
                        jni_str!("android/view/WindowInsets$Type"),
                        name,
                        jni_sig!("()I"),
                        &[],
                    )?
                    .i()?;
            }
            Ok(kind)
        };
        let bars_kind = kind(&[jni_str!("systemBars"), jni_str!("displayCutout")])?;
        let keyboard_kind = kind(&[jni_str!("ime")])?;
        let mut sides = |kind: i32| -> jni::errors::Result<[i32; 4]> {
            let edges = env
                .call_method(
                    &insets,
                    jni_str!("getInsets"),
                    jni_sig!("(I)Landroid/graphics/Insets;"),
                    &[kind.into()],
                )?
                .l()?;
            let mut sides = [0; 4];
            for (side, name) in sides.iter_mut().zip([
                jni_str!("left"),
                jni_str!("top"),
                jni_str!("right"),
                jni_str!("bottom"),
            ]) {
                *side = env.get_field(&edges, name, jni_sig!("I"))?.i()?;
            }
            Ok(sides)
        };
        let bars = sides(bars_kind)?;
        let keyboard = sides(keyboard_kind)?[3];
        Ok((bars, keyboard))
    })
}
