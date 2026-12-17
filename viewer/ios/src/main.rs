//! iPhone entry point of the Kečup Viewer: opens the package the customer
//! put in the app's Documents folder through the Files app or brought with
//! "Open in", and keeps the opened package and its comments in the app's
//! private Library, since iOS may end the app whenever it is in the background.
// An error is carried, never dropped (review 2026-11-02 TST-121).
#![deny(clippy::let_underscore_must_use, clippy::map_err_ignore)]

#[cfg(target_os = "ios")]
mod app_delegate;
#[cfg(any(test, target_os = "ios"))]
mod benchmark;
#[cfg(any(test, target_os = "ios"))]
mod documents;
#[cfg(any(test, target_os = "ios"))]
mod insets;
#[cfg(any(test, target_os = "ios"))]
mod model_name;
#[cfg(any(test, target_os = "ios"))]
mod open_in;
#[cfg(any(test, target_os = "ios"))]
mod saving;
#[cfg(any(test, target_os = "ios"))]
mod sharing;
#[cfg(target_os = "ios")]
mod uikit;

#[cfg(not(target_os = "ios"))]
fn main() {}

#[cfg(target_os = "ios")]
fn main() {
    use ketchup_rejection::dropped;
    use std::path::PathBuf;

    // The app's sandbox container.
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        dropped::log(format_args!("HOME, the app's container, is not set"));
        return;
    };
    let library = home.join("Library");
    let support = library.join("Application Support");
    let session_dir = support.join("session");
    if let Err(error) = ketchup_user_files::create_private_folder(&session_dir) {
        dropped::log(format_args!(
            "Creating {} failed: {error}",
            session_dir.display()
        ));
    }
    let caches = library.join("Caches");
    if let Err(error) = ketchup_user_files::create_private_folder(&caches)
        .and_then(|()| dropped::log_to_file(&caches.join("viewer.log")))
    {
        dropped::log(format_args!(
            "Logging to {} failed: {error}",
            caches.display()
        ));
    }
    std::panic::set_hook(Box::new(|info| dropped::log(format_args!("{info}"))));
    let Some(main_thread) = objc2_foundation::MainThreadMarker::new() else {
        dropped::log(format_args!("The Viewer was started off the main thread"));
        return;
    };
    // Kept to the end of main, which UIKit's run loop never returns to.
    let app_delegate = app_delegate::AppDelegate::install(home.join("Documents"), main_thread);
    let settings = support.join("viewer-settings.txt");
    let preferences = ketchup_viewer::preferences::Preferences::load(&settings);
    let mut options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        // UIKit's run loop never returns.
        run_and_return: false,
        ..Default::default()
    };
    let defaults = eframe::egui_wgpu::WgpuSetupCreateNew::default();
    options.wgpu_options.wgpu_setup =
        eframe::egui_wgpu::WgpuSetup::CreateNew(eframe::egui_wgpu::WgpuSetupCreateNew {
            instance_descriptor: eframe::wgpu::InstanceDescriptor {
                backends: eframe::wgpu::Backends::METAL,
                ..defaults.instance_descriptor.clone()
            },
            ..defaults
        });
    let result = eframe::run_native(
        "Kečup Viewer",
        options,
        Box::new(move |cc| {
            if let (Some(request), Some(render)) =
                (benchmark::request(&caches), &cc.wgpu_render_state)
            {
                let info = render.adapter.get_info();
                let gpu = format!("{} ({:?})", info.name, info.backend);
                run_benchmark(&request, &gpu, &render.device, &render.queue);
            }
            // No file dialogs on the iPhone: files come from and go to
            // Documents, and comments are sent with the share sheet.
            let mut app = ketchup_viewer::app::ViewerApp::new(cc.wgpu_render_state.clone())
                .with_preferences(preferences)
                .with_host_sharing();
            // What the customer had open when iOS ended the app; a package
            // brought since is opened once this is shown.
            let opening =
                ketchup_viewer::app::StartupOpen::start(&mut app, Some(session_dir.clone()), None);
            let opened_file = support.join("opened-document.txt");
            let seen = documents::remembered(&opened_file);
            let opened_comments_file = support.join("opened-comments.txt");
            Ok(Box::new(IosViewer {
                seen_comments: documents::remembered(&opened_comments_file),
                opened_comments_file,
                app,
                opening: Some(opening),
                opening_document: None,
                session_dir: Some(session_dir),
                session: None,
                documents: home.join("Documents"),
                tmp: home.join("tmp"),
                sharing: None,
                model_name: model_name::ModelName::remembered(support.join("model-name.txt")),
                seen,
                opened_file,
                looked: None,
                settings,
                safe_area_failed: false,
                keyboard: 0.0,
            }))
        }),
    );
    if let Err(error) = result {
        dropped::log(format_args!("Kečup Viewer iOS startup failed: {error}"));
    }
    drop(app_delegate);
}

/// Frames orbited and their size, as `ketchup-viewer --benchmark` on Windows
/// and on Android.
#[cfg(target_os = "ios")]
const BENCHMARK_FRAMES: usize = 300;
#[cfg(target_os = "ios")]
const BENCHMARK_SIZE: [u32; 2] = [1600, 900];

/// Measure the requested package on the window's GPU, write the report
/// beside it and drop the request; the start then continues as usual.
#[cfg(target_os = "ios")]
fn run_benchmark(
    request: &std::path::Path,
    gpu: &str,
    device: &eframe::wgpu::Device,
    queue: &eframe::wgpu::Queue,
) {
    use ketchup_rejection::dropped;

    let measured = match ketchup_viewer::app::benchmark::run(
        device,
        queue,
        request,
        BENCHMARK_SIZE,
        BENCHMARK_FRAMES,
    ) {
        Ok(result) => {
            let peak = match benchmark::peak_memory_bytes() {
                Ok(bytes) => Some(bytes),
                Err(error) => {
                    dropped::log(format_args!("Reading the peak memory failed: {error}"));
                    None
                }
            };
            benchmark::report_with_peak(&result.report(), peak)
        }
        Err(error) => format!(
            "[{}] at {}: {} Fix: {}\n",
            error.code(),
            error.target_name(),
            error.reason_text(),
            error.fix_hint_text()
        ),
    };
    let report = format!(
        "Ketchup Viewer {} on {gpu}\n{measured}",
        env!("CARGO_PKG_VERSION")
    );
    // Through ketchup-user-files like the Viewer's other files: no link is followed.
    let written = ketchup_user_files::side_file(&benchmark::report_path(request), true)
        .and_then(|mut file| std::io::Write::write_all(&mut file, report.as_bytes()));
    if let Err(error) = written {
        dropped::log(format_args!("Writing the benchmark report failed: {error}"));
    }
    if let Err(error) = std::fs::remove_file(request) {
        dropped::log(format_args!(
            "Removing the benchmark request failed: {error}"
        ));
    }
}

/// How often the Documents folder is looked at for a package just brought.
#[cfg(target_os = "ios")]
const LOOK_EVERY: std::time::Duration = std::time::Duration::from_secs(1);

#[cfg(target_os = "ios")]
struct IosViewer {
    app: ketchup_viewer::app::ViewerApp,
    /// The kept session, then each package brought, being read.
    opening: Option<ketchup_viewer::app::StartupOpen>,
    /// The package `opening` reads, when it is one brought.
    opening_document: Option<std::path::PathBuf>,
    /// Private storage, until the kept session is read.
    session_dir: Option<std::path::PathBuf>,
    /// Keeps the opened package and its comments for the next start.
    session: Option<ketchup_viewer::app::SessionKeeper>,
    /// The app's Documents folder, shown in the Files app.
    documents: std::path::PathBuf,
    /// The app's tmp folder, where files to share are written.
    tmp: std::path::PathBuf,
    /// A comments file written to share, for the share sheet to show.
    sharing: Option<std::path::PathBuf>,
    /// The package last brought, opened or refused for unsaved comments, or
    /// the commented copy last saved, which is not brought.
    seen: Option<documents::Document>,
    /// File name of the package open, for the names comments are saved under.
    model_name: model_name::ModelName,
    /// Where `seen` is remembered for the next start.
    opened_file: std::path::PathBuf,
    /// The comments file last brought or saved, opened or not.
    seen_comments: Option<documents::Document>,
    /// Where `seen_comments` is remembered for the next start.
    opened_comments_file: std::path::PathBuf,
    /// When Documents was last looked at.
    looked: Option<std::time::Instant>,
    /// The Viewer settings file in private storage.
    settings: std::path::PathBuf,
    /// Reading the safe area failed and was logged once.
    safe_area_failed: bool,
    /// Points of on-screen keyboard above the safe area's bottom last frame.
    keyboard: f64,
}

#[cfg(target_os = "ios")]
impl IosViewer {
    fn log(error: &ketchup_rejection::Rejection) {
        // The rejection's text ends with its fix already.
        ketchup_rejection::dropped::log(format_args!("{error}"));
    }

    /// What the Viewer shows keeps above the on-screen keyboard, which slides in after a
    /// field takes the focus, so it is looked at often while typing; when it
    /// goes away by itself, typing ends so the next tap brings it back.
    fn follow_keyboard(&mut self, ctx: &eframe::egui::Context, keyboard: f64) {
        let typing = ctx.wants_keyboard_input();
        if typing || keyboard > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if (keyboard > 0.0) != (self.keyboard > 0.0) {
            ketchup_rejection::dropped::log(format_args!(
                "On-screen keyboard covers {keyboard:.0} points above the safe area"
            ));
            if typing && keyboard <= 0.0 {
                ctx.memory_mut(|memory| memory.stop_text_input());
            }
        }
        self.keyboard = keyboard;
    }

    /// Shows what is read once it is; the first opening is the kept session.
    fn finish_opening(&mut self) {
        let Some(opening) = self.opening.take_if(|opening| opening.is_finished()) else {
            return;
        };
        let document = self.opening_document.take();
        let (session, failures) = opening.finish(&mut self.app);
        failures.iter().for_each(Self::log);
        if document.is_some() {
            self.model_name.finished(failures.is_empty());
        }
        // A refused package leaves the model open before, whose counts these
        // are, so only a package that opened is named.
        if let Some([components, scenes, comments]) = self.app.opened_counts() {
            match (&session, &document) {
                (Some(_), _) => ketchup_rejection::dropped::log(format_args!(
                    "Opened the kept session: {components} components, {scenes} scenes, \
                     {comments} comments, unsaved {}",
                    self.app.has_unsaved_comments()
                )),
                (None, Some(path)) if failures.is_empty() => {
                    ketchup_rejection::dropped::log(format_args!(
                        "Opened {}: {components} components, {scenes} scenes, {comments} comments",
                        path.display()
                    ));
                }
                _ => {}
            }
        }
        if let Some(dir) = self.session_dir.take() {
            self.session = Some(ketchup_viewer::app::SessionKeeper::new(dir, session));
        }
    }

    /// Opens a package brought to Documents since the last look, unless the
    /// comments it would replace are unsaved: then the Viewer warns, and
    /// bringing the package again replaces them.
    fn open_arrival(&mut self) {
        if self.opening.is_some()
            || self
                .looked
                .is_some_and(|looked| looked.elapsed() < LOOK_EVERY)
        {
            return;
        }
        self.looked = Some(std::time::Instant::now());
        let Some(arrived) = documents::arrival(&self.documents, self.seen.as_ref()) else {
            self.open_comments_arrival();
            return;
        };
        if self.app.may_discard_comments() {
            self.open_document(arrived);
        } else {
            self.see(arrived);
        }
    }

    /// Opens a comments file brought since the last look, once the package
    /// brought with it is open, unless the comments it would replace are
    /// unsaved: then the Viewer warns, and bringing the file again replaces them.
    fn open_comments_arrival(&mut self) {
        let Some(arrived) = saving::comments_arrival(&self.documents, self.seen_comments.as_ref())
        else {
            return;
        };
        let path = arrived.path.clone();
        self.see_comments(arrived);
        if !self.app.may_discard_comments() {
            return;
        }
        if let Err(error) = self.open_comments_file(&path) {
            Self::log(&error);
            self.app.report(error);
        }
    }

    /// Takes the comments file `document` as seen, for this run and the next start.
    fn see_comments(&mut self, document: documents::Document) {
        if let Err(error) = documents::remember(&self.opened_comments_file, &document) {
            ketchup_rejection::dropped::log(format_args!(
                "Remembering {} failed: {error}",
                document.path.display()
            ));
        }
        self.seen_comments = Some(document);
    }

    fn open_comments_file(
        &mut self,
        path: &std::path::Path,
    ) -> Result<(), ketchup_rejection::Rejection> {
        let file = std::fs::File::open(path).map_err(|error| {
            ketchup_rejection::Rejection::new(
                "viewer.ios.read",
                ketchup_rejection::RejectionPhase::Io,
            )
            .target(path.display().to_string())
            .caused_by(error)
        })?;
        self.app.open_comments(file)?;
        if let Some([components, scenes, comments]) = self.app.opened_counts() {
            ketchup_rejection::dropped::log(format_args!(
                "Opened {}: {components} components, {scenes} scenes, {comments} comments",
                path.display()
            ));
        }
        Ok(())
    }

    /// Takes `document` as seen, for this run and the next start.
    fn see(&mut self, document: documents::Document) {
        if let Err(error) = documents::remember(&self.opened_file, &document) {
            ketchup_rejection::dropped::log(format_args!(
                "Remembering {} failed: {error}",
                document.path.display()
            ));
        }
        self.seen = Some(document);
    }

    fn open_document(&mut self, document: documents::Document) {
        let path = document.path.clone();
        self.model_name.reading(&path);
        self.see(document);
        self.opening_document = Some(path.clone());
        self.opening = Some(ketchup_viewer::app::StartupOpen::start(
            &mut self.app,
            None,
            Some(path),
        ));
    }

    /// Does the file action the customer asked for, in Documents.
    fn file_request(
        &mut self,
        request: ketchup_viewer::app::FileRequest,
    ) -> Result<(), ketchup_rejection::Rejection> {
        use ketchup_rejection::{Rejection, RejectionPhase};
        use ketchup_viewer::app::FileRequest;
        let not_found = |code: &'static str, what: &str| {
            Rejection::new(code, RejectionPhase::Io)
                .reason(format!("There is no {what} in the Kečup Viewer folder"))
                .fix_hint(format!(
                    "Put the {what} in Files › On My iPhone › Kečup Viewer, or open it \
                     from Mail with Open in › Kečup Viewer, and tap the button again"
                ))
        };
        let (bytes, written, suffix) = match request {
            FileRequest::OpenPackage => {
                let newest = documents::newest(&self.documents, "ketchup-view")
                    .ok_or_else(|| not_found("viewer.ios.no-package", ".ketchup-view file"))?;
                self.open_document(newest);
                return Ok(());
            }
            FileRequest::OpenComments => {
                let newest = saving::newest_comments(&self.documents)
                    .ok_or_else(|| not_found("viewer.ios.no-comments", ".ketchup-comments file"))?;
                let path = newest.path.clone();
                self.see_comments(newest);
                return self.open_comments_file(&path);
            }
            FileRequest::SaveComments => {
                let mut bytes = Vec::new();
                let written = self.app.save_comments(&mut bytes)?;
                (bytes, written, ".ketchup-comments")
            }
            FileRequest::SaveCommentedCopy => {
                let mut bytes = Vec::new();
                let written = self.app.save_commented_copy(&mut bytes)?;
                (bytes, written, "-comments.ketchup-view")
            }
            // The share sheet never says whether anything was sent, so the
            // comments stay unsaved.
            FileRequest::ShareComments => {
                let mut bytes = Vec::new();
                if self.app.save_comments(&mut bytes)?.is_none() {
                    return Ok(());
                }
                let name = ketchup_viewer::share::download_name(
                    self.model_name.get(),
                    ".ketchup-comments",
                );
                self.sharing = sharing::shared_file(&self.tmp, &name, &bytes)?;
                return Ok(());
            }
            // Not offered here: nothing is kept elsewhere.
            FileRequest::SaveKept => return Ok(()),
        };
        // Nothing open, nothing to save.
        if bytes.is_empty() {
            return Ok(());
        }
        let name = ketchup_viewer::share::download_name(self.model_name.get(), suffix);
        let (saved, ()) = saving::save_into(&self.documents, &name, |file| {
            std::io::Write::write_all(file, &bytes).map_err(|error| {
                Rejection::new("viewer.ios.write", RejectionPhase::Io)
                    .target(name.clone())
                    .caused_by(error)
            })
        })?;
        self.app.comments_written(written);
        if saved.path.extension() == Some(std::ffi::OsStr::new("ketchup-view")) {
            self.see(saved);
        } else {
            self.see_comments(saved);
        }
        Ok(())
    }
}

#[cfg(target_os = "ios")]
impl eframe::App for IosViewer {
    fn update(&mut self, ctx: &eframe::egui::Context, frame: &mut eframe::Frame) {
        self.finish_opening();
        if self.session_dir.is_none() {
            self.open_arrival();
        }
        // Read every frame: rotating moves the Dynamic Island to a side.
        let native_pixels_per_point = ctx
            .input(|input| input.viewport().native_pixels_per_point)
            .unwrap_or(1.0);
        let (points, keyboard) = match uikit::safe_area_points(frame) {
            Ok(read) => read,
            Err(error) => {
                if !self.safe_area_failed {
                    ketchup_rejection::dropped::log(format_args!(
                        "Reading the safe area failed: {error}"
                    ));
                    self.safe_area_failed = true;
                }
                ([0.0; 4], 0.0)
            }
        };
        let insets = insets::insets_px(points, native_pixels_per_point);
        ketchup_viewer::safe_area::reserve_safe_area(ctx, insets);
        self.follow_keyboard(ctx, keyboard);
        self.app.update(ctx, frame);
        for request in self.app.take_file_requests() {
            if let Err(error) = self.file_request(request) {
                Self::log(&error);
                self.app.report(error);
            }
        }
        if let Some(path) = self.sharing.take() {
            let button = self
                .app
                .share_anchor()
                .map(|rect| [rect.min.x, rect.min.y, rect.max.x, rect.max.y]);
            let pixels_per_point = ctx.pixels_per_point();
            let shown = uikit::with_view(frame, |view| {
                let size = view.bounds().size;
                let source = sharing::popover_source(
                    button,
                    pixels_per_point,
                    native_pixels_per_point,
                    [size.width, size.height],
                );
                uikit::present_share_sheet(view, &path, source)
            });
            let shown = shown.unwrap_or_else(|error| {
                Err(ketchup_rejection::Rejection::new(
                    "viewer.ios.share",
                    ketchup_rejection::RejectionPhase::Io,
                )
                .target(path.display().to_string())
                .caused_by(error))
            });
            if let Err(error) = shown {
                Self::log(&error);
                self.app.report(error);
            }
        }
        if self.opening.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        ctx.request_repaint_after(LOOK_EVERY);
        if let Some(preferences) = self.app.take_changed_preferences()
            && let Err(error) = preferences.save(&self.settings)
        {
            Self::log(&error);
            self.app.report(error);
        }
        // Every change to the package or its comments is kept as it happens.
        if let Some(session) = &mut self.session {
            if let Err(error) = session.keep(&mut self.app) {
                Self::log(&error);
            }
            if session.writing() {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    }
}
