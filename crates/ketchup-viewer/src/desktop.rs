//! Desktop start shared by the Windows binary and the macOS app:
//! `ketchup-viewer [file]` opens a window, `--verify-open <file>` only reads
//! the file and prints what it holds (installers use it to prove the
//! installed Viewer reads packages), `--benchmark <file>` prints how fast it
//! opens, draws and picks the package. Files the system hands over while the
//! Viewer runs (macOS Finder, "Open with") arrive through [`OpenRequests`].

use crate::app::ViewerApp;
use crate::preferences::{DESKTOP_FILE, Preferences, desktop_settings_folder};
use eframe::egui;
use ketchup_rejection::Rejection;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError};

/// Files the operating system asked the Viewer to open, filled by the
/// platform layer and opened by the window on its next frame.
#[derive(Clone, Default)]
pub struct OpenRequests(Arc<Mutex<Inbox>>);

#[derive(Default)]
struct Inbox {
    paths: Vec<PathBuf>,
    /// The window to wake once it exists; files arriving earlier wait.
    context: Option<egui::Context>,
}

impl OpenRequests {
    /// Queue `path` and wake the window. It is not brought forward: the
    /// system activates the Viewer for a Finder or `open` hand-over and
    /// leaves it in the background for `open -g`.
    pub fn push(&self, path: PathBuf) {
        let mut inbox = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        inbox.paths.push(path);
        if let Some(context) = &inbox.context {
            context.request_repaint();
        }
    }

    fn attach(&self, context: &egui::Context) {
        let mut inbox = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        inbox.context = Some(context.clone());
    }

    fn take(&self) -> Vec<PathBuf> {
        let mut inbox = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut inbox.paths)
    }
}

/// Run the desktop Viewer with the process arguments.
pub fn main(requests: OpenRequests) -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_deref() == Some(std::ffi::OsStr::new("--verify-open")) {
        return verify_open(args.next().map(command_line_path));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--benchmark")) {
        return benchmark(args.next().map(command_line_path));
    }
    if let Some(path) = first {
        requests.push(command_line_path(path));
    }
    // Started without a console, the window logs to a file (review 2026-11-04 r19 TST-160).
    ketchup_rejection::dropped::log_window_to("Ketchup Viewer", "viewer.log");
    let settings = desktop_settings_folder();
    let preferences = settings
        .as_ref()
        .map(|folder| Preferences::load(&folder.path().join(DESKTOP_FILE)))
        .unwrap_or_default();
    let result = eframe::run_native(
        "Kečup Viewer",
        native_options(),
        Box::new(move |cc| {
            requests.attach(&cc.egui_ctx);
            let app = ViewerApp::new(cc.wgpu_render_state.clone()).with_preferences(preferences);
            Ok(Box::new(DesktopViewer {
                app,
                requests,
                settings,
            }))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // In the window's log file: it has no console (review 2026-11-06 UI-181).
            ketchup_rejection::log!("the window could not open: {error}");
            ExitCode::FAILURE
        }
    }
}

/// A file named on the command line, made full against the folder the Viewer
/// was started in: a bare `x.ketchup-comments` has no folder to find its
/// package in, and the window remembers files by path.
fn command_line_path(argument: std::ffi::OsString) -> PathBuf {
    let path = PathBuf::from(argument);
    std::path::absolute(&path).unwrap_or(path)
}

fn native_options() -> eframe::NativeOptions {
    eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default().with_icon(window_icon()),
        event_loop_builder: launch_as_the_system_asks(),
        ..Default::default()
    }
}

/// winit activates a macOS app at launch even when it was started with
/// `open -g -j`, which showed the window (Mac message 6602); the system
/// already activates the Viewer when Finder or a plain `open` starts it.
#[cfg(target_os = "macos")]
fn launch_as_the_system_asks() -> Option<eframe::EventLoopBuilderHook> {
    use winit::platform::macos::EventLoopBuilderExtMacOS;
    Some(Box::new(|builder| {
        builder.with_activate_ignoring_other_apps(false);
    }))
}

#[cfg(not(target_os = "macos"))]
fn launch_as_the_system_asks() -> Option<eframe::EventLoopBuilderHook> {
    None
}

/// The Viewer icon on the title bar and taskbar: the editor's ketchup artwork
/// on a green background with a large eye (from `scripts/make_app_icon.py`).
#[must_use]
pub fn window_icon() -> egui::IconData {
    const SIDE: u32 = 128;
    egui::IconData {
        rgba: include_bytes!("../assets/ketchup-viewer-128.rgba").to_vec(),
        width: SIDE,
        height: SIDE,
    }
}

struct DesktopViewer {
    app: ViewerApp,
    requests: OpenRequests,
    /// `None` without a per-user settings folder: settings last until the Viewer closes.
    settings: Option<ketchup_user_files::UserFolder>,
}

impl eframe::App for DesktopViewer {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // Unsaved comments only warn, like the Open button; handing the file
        // over again (a second double-click) discards them.
        let paths = self.requests.take();
        if !paths.is_empty() && self.app.may_discard_comments() {
            for path in paths {
                match open_handed_over(&mut self.app, &path) {
                    Ok(opened) => ketchup_rejection::log!("{opened}"),
                    Err(error) => {
                        ketchup_rejection::log!("{error}");
                        if let Some(kept) = still_open(&self.app) {
                            ketchup_rejection::log!("{kept}");
                        }
                        self.app.report(error);
                    }
                }
            }
        }
        self.app.update(ctx, frame);
        if let (Some(preferences), Some(folder)) =
            (self.app.take_changed_preferences(), &self.settings)
            && let Err(error) = preferences.save_in(folder)
        {
            ketchup_rejection::log!("{error}");
            self.app.report(error);
        }
    }
}

/// Open a file the system handed over and say what it held, for the
/// window's log: a Finder or `open` hand-over has no console to show it on.
fn open_handed_over(app: &mut ViewerApp, path: &Path) -> Result<String, Rejection> {
    app.open_path(path)?;
    let name = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy();
    Ok(match app.opened_counts() {
        Some([components, scenes, comments]) => {
            format!("Opened {name}: {components} components, {scenes} scenes, {comments} comments")
        }
        None => format!("Opened {name}"),
    })
}

/// What stays open after a refused hand-over, for the window's log: the
/// only sign, without a look at the window, that the model was kept.
fn still_open(app: &ViewerApp) -> Option<String> {
    let [components, scenes, comments] = app.opened_counts()?;
    Some(format!(
        "Still open: {components} components, {scenes} scenes, {comments} comments"
    ))
}

fn verify_open(path: Option<PathBuf>) -> ExitCode {
    let Some(path) = path else {
        eprintln!("usage: ketchup-viewer --verify-open <file.ketchup-view|file.ketchup-comments>");
        return ExitCode::FAILURE;
    };
    let mut app = ViewerApp::new(None);
    if let Err(error) = app.open_path(&path) {
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }
    let Some([components, scenes, comments]) = app.opened_counts() else {
        return ExitCode::FAILURE;
    };
    println!(
        "Ketchup Viewer {} opened {components} components, {scenes} scenes, {comments} comments",
        env!("CARGO_PKG_VERSION")
    );
    ExitCode::SUCCESS
}

/// Frames orbited by `--benchmark`, at a common laptop window size.
const BENCHMARK_FRAMES: usize = 300;
const BENCHMARK_SIZE: [u32; 2] = [1600, 900];

/// `--benchmark <file>`: open, draw and pick on the GPU the window would
/// use, and print the timings (`crate::app::benchmark`).
fn benchmark(path: Option<PathBuf>) -> ExitCode {
    let Some(path) = path else {
        eprintln!("usage: ketchup-viewer --benchmark <file.ketchup-view>");
        return ExitCode::FAILURE;
    };
    let instance = wgpu::Instance::default();
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    })) else {
        eprintln!("viewer.benchmark.gpu: no GPU adapter");
        return ExitCode::FAILURE;
    };
    let device = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()));
    let Ok((device, queue)) = device else {
        eprintln!("viewer.benchmark.gpu: the GPU device could not be created");
        return ExitCode::FAILURE;
    };
    let info = adapter.get_info();
    println!(
        "Ketchup Viewer {} on {} ({:?})",
        env!("CARGO_PKG_VERSION"),
        info.name,
        info.backend
    );
    match crate::app::benchmark::run(&device, &queue, &path, BENCHMARK_SIZE, BENCHMARK_FRAMES) {
        Ok(result) => {
            print!("{}", result.report());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hand-over must not bring the window forward itself: Finder and a
    /// plain `open` activate the Viewer through the system, while `open -g -j`
    /// (V9p, the Mac check) must leave it hidden. A Focus command activated
    /// the app and showed its window on the Mac (Mac message 6602).
    #[test]
    fn a_hand_over_to_a_running_window_does_not_bring_it_forward() {
        let context = egui::Context::default();
        let requests = OpenRequests::default();
        requests.attach(&context);
        let output = context.run(egui::RawInput::default(), |_| {
            requests.push(PathBuf::from("model.ketchup-view"));
        });
        let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(
            !commands.contains(&egui::ViewportCommand::Focus),
            "a hand-over sent {commands:?}"
        );
        assert_eq!(requests.take(), [PathBuf::from("model.ketchup-view")]);
    }

    /// Finder and `open` hand a file to the window, which has no console:
    /// its log line is the only sign that the hand-over arrived and what it held.
    #[test]
    fn a_handed_over_comments_file_is_logged_with_what_it_opened() {
        let directory =
            std::env::temp_dir().join(format!("ketchup-viewer-handed-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let package = crate::app::tests::scene_package();
        package
            .write(std::fs::File::create(directory.join("kuchyňa.ketchup-view")).unwrap())
            .unwrap();
        let mut comments = ketchup_view_format::Comments::new(&package).unwrap();
        comments.comments.push(ketchup_view_format::Comment {
            id: 1,
            author: Some("Jana".into()),
            text: "Raise the shelf".into(),
            view: ketchup_view_format::CommentView {
                camera: package.manifest.scenes[0].camera.clone(),
                hidden: vec![],
                style: ketchup_view_format::DisplayStyle::Shaded,
                section: None,
                scene: None,
                shown: None,
            },
            selected: None,
            arrows: vec![],
        });
        let returned = directory.join("od zákazníka.ketchup-comments");
        comments
            .write(std::fs::File::create(&returned).unwrap(), &package)
            .unwrap();

        let mut app = ViewerApp::new(None);
        let line = open_handed_over(&mut app, &returned).expect("comments beside their package");
        assert_eq!(
            line,
            format!(
                "Opened od zákazníka.ketchup-comments: {} components, {} scenes, 1 comments",
                package.manifest.occurrences.len(),
                package.manifest.scenes.len()
            )
        );
        std::fs::remove_dir_all(&directory).unwrap();
    }

    /// V9p: a cut-short package handed over is refused and the log says the
    /// model open before is still there, which the macOS check reads.
    #[test]
    fn a_refused_hand_over_logs_what_stays_open() {
        let path = std::env::temp_dir().join(format!("ketchup-viewer-cut-{}", std::process::id()));
        let package = crate::app::tests::scene_package();
        let mut bytes = Vec::new();
        package.write(&mut bytes).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
        let mut app = ViewerApp::new(None);
        assert_eq!(still_open(&app), None);
        app.open(bytes.as_slice()).unwrap();

        let error = open_handed_over(&mut app, &path).unwrap_err();
        assert_eq!(error.code(), "viewer.package.invalid");
        assert_eq!(
            still_open(&app).as_deref(),
            Some(
                format!(
                    "Still open: {} components, {} scenes, 0 comments",
                    package.manifest.occurrences.len(),
                    package.manifest.scenes.len()
                )
                .as_str()
            )
        );
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn the_window_carries_the_viewer_icon() {
        let icon = native_options()
            .viewport
            .icon
            .expect("the Viewer window must carry its icon");
        assert_eq!(*icon, window_icon());
    }

    #[test]
    fn viewer_icon_is_transparent_in_the_corners_and_differs_from_the_editor() {
        let icon = window_icon();
        let side = icon.width as usize;
        assert_eq!((icon.width, icon.height), (128, 128));
        assert_eq!(icon.rgba.len(), side * side * 4);
        let pixel = |x: usize, y: usize| &icon.rgba[(y * side + x) * 4..(y * side + x) * 4 + 4];
        for (x, y) in [(0, 0), (side - 1, 0), (0, side - 1), (side - 1, side - 1)] {
            assert_eq!(pixel(x, y)[3], 0, "corner ({x}, {y}) must be transparent");
        }
        assert_eq!(pixel(side / 2, side / 2)[3], 255);
        // The large eye over the lower half: dark pupil in its middle, white beside it.
        let eye_y = side * 72 / 100;
        assert_eq!(pixel(side / 2, eye_y), [10, 20, 40, 255]);
        assert_eq!(pixel(side * 23 / 100, eye_y), [255, 255, 255, 255]);
        // Green background instead of the editor's blue.
        let &[r, g, b, _] = pixel(side * 8 / 100, side * 31 / 100) else {
            unreachable!("an RGBA pixel has four channels")
        };
        assert!(g > r && g > b, "background must be green, got {r} {g} {b}");
        let editor = include_bytes!("../../ketchup-app/assets/ketchup-128.rgba");
        assert_ne!(icon.rgba.as_slice(), editor.as_slice());
    }
}
