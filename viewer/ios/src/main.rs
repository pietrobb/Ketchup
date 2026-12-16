//! iPhone entry point of the Kečup Viewer: opens the package the customer
//! put in the app's Documents folder through the Files app or brought with
//! "Open in", and keeps the opened package and its comments in the app's
//! private Library, since iOS may end the app whenever it is in the background.
// An error is carried, never dropped (review 2026-11-02 TST-121).
#![deny(clippy::let_underscore_must_use, clippy::map_err_ignore)]

#[cfg(any(test, target_os = "ios"))]
mod documents;
#[cfg(any(test, target_os = "ios"))]
mod insets;
#[cfg(any(test, target_os = "ios"))]
mod saving;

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
            // No file dialogs on the iPhone: files come from and go to Documents.
            let mut app = ketchup_viewer::app::ViewerApp::new(cc.wgpu_render_state.clone())
                .with_preferences(preferences)
                .with_host_files();
            // What the customer had open when iOS ended the app; a package
            // brought since is opened once this is shown.
            let opening =
                ketchup_viewer::app::StartupOpen::start(&mut app, Some(session_dir.clone()), None);
            let opened_file = support.join("opened-document.txt");
            let seen = documents::remembered(&opened_file);
            Ok(Box::new(IosViewer {
                app,
                opening: Some(opening),
                session_dir: Some(session_dir),
                session: None,
                documents: home.join("Documents"),
                model_name: seen.as_ref().and_then(|seen| file_name(&seen.path)),
                seen,
                opened_file,
                looked: None,
                settings,
                safe_area_failed: false,
            }))
        }),
    );
    if let Err(error) = result {
        dropped::log(format_args!("Kečup Viewer iOS startup failed: {error}"));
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
    /// Private storage, until the kept session is read.
    session_dir: Option<std::path::PathBuf>,
    /// Keeps the opened package and its comments for the next start.
    session: Option<ketchup_viewer::app::SessionKeeper>,
    /// The app's Documents folder, shown in the Files app.
    documents: std::path::PathBuf,
    /// The package last brought, opened or refused for unsaved comments, or
    /// the commented copy last saved, which is not brought.
    seen: Option<documents::Document>,
    /// File name of the package last opened, for the names comments are saved under.
    model_name: Option<String>,
    /// Where `seen` is remembered for the next start.
    opened_file: std::path::PathBuf,
    /// When Documents was last looked at.
    looked: Option<std::time::Instant>,
    /// The Viewer settings file in private storage.
    settings: std::path::PathBuf,
    /// Reading the safe area failed and was logged once.
    safe_area_failed: bool,
}

#[cfg(target_os = "ios")]
impl IosViewer {
    fn log(error: &ketchup_rejection::Rejection) {
        ketchup_rejection::dropped::log(format_args!("{error}; {}", error.fix_hint_text()));
    }

    /// Shows what is read once it is; the first opening is the kept session.
    fn finish_opening(&mut self) {
        let Some(opening) = self.opening.take_if(|opening| opening.is_finished()) else {
            return;
        };
        let (session, failures) = opening.finish(&mut self.app);
        failures.iter().for_each(Self::log);
        if let Some([components, scenes, comments]) = self.app.opened_counts() {
            ketchup_rejection::dropped::log(format_args!(
                "Opened {components} components, {scenes} scenes, {comments} comments"
            ));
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
            return;
        };
        if self.app.may_discard_comments() {
            self.open_document(arrived);
        } else {
            self.see(arrived);
        }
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
        self.model_name = file_name(&path);
        self.see(document);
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
                let file = std::fs::File::open(&newest.path).map_err(|error| {
                    Rejection::new("viewer.ios.read", RejectionPhase::Io)
                        .target(newest.path.display().to_string())
                        .caused_by(error)
                })?;
                return self.app.open_comments(file);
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
            // Neither is offered here: no share sheet yet, nothing kept elsewhere.
            FileRequest::ShareComments | FileRequest::SaveKept => return Ok(()),
        };
        // Nothing open, nothing to save.
        if bytes.is_empty() {
            return Ok(());
        }
        let name = ketchup_viewer::share::download_name(self.model_name.as_deref(), suffix);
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
        }
        Ok(())
    }
}

/// The file name of `path`, when it reads as text.
#[cfg(target_os = "ios")]
fn file_name(path: &std::path::Path) -> Option<String> {
    path.file_name()?.to_str().map(str::to_owned)
}

/// `safeAreaInsets` of winit's view in points as [top, left, bottom, right]:
/// the status bar, the notch or Dynamic Island and the home indicator.
#[cfg(target_os = "ios")]
fn safe_area_points(frame: &eframe::Frame) -> Result<[f64; 4], raw_window_handle::HandleError> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = frame.window_handle()?;
    // winit on iOS always hands over UIKit's view.
    let RawWindowHandle::UiKit(uikit) = handle.as_raw() else {
        return Err(raw_window_handle::HandleError::NotSupported);
    };
    // SAFETY: the handle borrows winit's live UIView for this call, and egui
    // updates on the main thread UIKit requires.
    #[allow(unsafe_code)]
    let view = unsafe { uikit.ui_view.cast::<objc2_ui_kit::UIView>().as_ref() };
    let insets = view.safeAreaInsets();
    Ok([insets.top, insets.left, insets.bottom, insets.right])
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
        let points = match safe_area_points(frame) {
            Ok(points) => points,
            Err(error) => {
                if !self.safe_area_failed {
                    ketchup_rejection::dropped::log(format_args!(
                        "Reading the safe area failed: {error}"
                    ));
                    self.safe_area_failed = true;
                }
                [0.0; 4]
            }
        };
        let insets = insets::insets_px(points, native_pixels_per_point);
        ketchup_viewer::safe_area::reserve_safe_area(ctx, insets);
        self.app.update(ctx, frame);
        for request in self.app.take_file_requests() {
            if let Err(error) = self.file_request(request) {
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
