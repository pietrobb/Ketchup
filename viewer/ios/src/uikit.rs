//! UIKit seen from egui: winit's view, its safe area and the on-screen keyboard
//! over it, and the share sheet shown over it.
// winit's live UIView and UIKit's calls, each block saying why it holds.
#![allow(unsafe_code)]

/// Answers `use_view` with winit's UIView.
pub fn with_view<T>(
    frame: &eframe::Frame,
    use_view: impl FnOnce(&objc2_ui_kit::UIView) -> T,
) -> Result<T, raw_window_handle::HandleError> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = frame.window_handle()?;
    // winit on iOS always hands over UIKit's view.
    let RawWindowHandle::UiKit(uikit) = handle.as_raw() else {
        return Err(raw_window_handle::HandleError::NotSupported);
    };
    // SAFETY: the handle borrows winit's live UIView for this call, and egui
    // updates on the main thread UIKit requires.
    let view = unsafe { uikit.ui_view.cast::<objc2_ui_kit::UIView>().as_ref() };
    Ok(use_view(view))
}

/// `safeAreaInsets` of winit's view in points as [top, left, bottom, right]:
/// the status bar, the notch or Dynamic Island and the home indicator, with
/// the bottom raised over the on-screen keyboard, which winit does not
/// report; and how far the keyboard rises above the safe area.
pub fn safe_area_points(
    frame: &eframe::Frame,
) -> Result<([f64; 4], f64), raw_window_handle::HandleError> {
    with_view(frame, |view| {
        let insets = view.safeAreaInsets();
        // SAFETY: on the main thread egui updates on, with winit's live view;
        // the keyboard layout guide is UIKit's own since iOS 15, the app's
        // minimum. Laying the view out first moves the guide to the keyboard.
        let keyboard_top = unsafe {
            view.layoutIfNeeded();
            view.keyboardLayoutGuide().layoutFrame().origin.y
        };
        crate::insets::over_keyboard(
            [insets.top, insets.left, insets.bottom, insets.right],
            view.bounds().size.height,
            keyboard_top,
        )
    })
}

/// Opens the share sheet with the file at `path`, over whatever the app's
/// window shows; on an iPad the sheet is a popover pointing at `source`,
/// UIKit's [x, y, width, height] in points of `view`, without which it fails.
pub fn present_share_sheet(
    view: &objc2_ui_kit::UIView,
    path: &std::path::Path,
    source: [f64; 4],
) -> Result<(), ketchup_rejection::Rejection> {
    use ketchup_rejection::{Rejection, RejectionPhase};
    use objc2::rc::Retained;
    use objc2_foundation::{CGPoint, CGRect, CGSize, MainThreadMarker, NSArray, NSString, NSURL};
    use objc2_ui_kit::UIActivityViewController;
    let failed = |reason: &str| {
        Rejection::new("viewer.ios.share", RejectionPhase::Io)
            .target(path.display().to_string())
            .reason(reason.to_owned())
            .fix_hint("Save the comments for the author and send them on from the Files app")
    };
    let main_thread = MainThreadMarker::new()
        .ok_or_else(|| failed("The share sheet opens only from the main thread"))?;
    let mut shown = view
        .window()
        .and_then(|window| window.rootViewController())
        .ok_or_else(|| failed("The app's window has no view controller to show the share sheet"))?;
    let path = path
        .to_str()
        .ok_or_else(|| failed("The shared file's path is not text"))?;
    let [x, y, width, height] = source;
    // SAFETY: on the main thread, with live objects of the classes each
    // method is declared on; the URL is a file URL of a file just written.
    unsafe {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        let items = NSArray::from_vec(vec![Retained::into_super(Retained::into_super(url))]);
        let sheet = UIActivityViewController::initWithActivityItems_applicationActivities(
            main_thread.alloc(),
            &items,
            None,
        );
        if let Some(popover) = sheet.popoverPresentationController() {
            popover.setSourceView(Some(view));
            popover.setSourceRect(CGRect::new(CGPoint::new(x, y), CGSize::new(width, height)));
        }
        while let Some(presented) = shown.presentedViewController() {
            shown = presented;
        }
        shown.presentViewController_animated_completion(&sheet, true, None);
    }
    Ok(())
}
