//! winit starts UIKit without an app delegate, so the URL of a file brought
//! with "Open in" reached nobody and iOS removed the file again. This delegate
//! is set once UIKit has launched and keeps a copy of each such file
//! (open_in.rs); the customer's own file is only read.
// UIKit's classes and calls, used as their declarations say.
#![allow(unsafe_code)]

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{ClassType, DeclaredClass, declare_class, msg_send_id, mutability, sel};
use objc2_foundation::{
    MainThreadMarker, NSDictionary, NSNotification, NSNotificationCenter, NSURL,
};
use objc2_ui_kit::{
    UIApplication, UIApplicationDelegate, UIApplicationDidFinishLaunchingNotification,
    UIApplicationLaunchOptionsURLKey, UIApplicationOpenURLOptionsKey,
};
use std::cell::RefCell;
use std::path::PathBuf;

pub struct Ivars {
    /// The app's Documents folder.
    documents: PathBuf,
    /// The file last kept: a start by "Open in" hands it over twice, the
    /// customer's file in the launch options and iOS's copy in tmp to
    /// `application:openURL:options:`.
    last: RefCell<Option<crate::open_in::Last>>,
}

declare_class!(
    pub struct AppDelegate;

    unsafe impl ClassType for AppDelegate {
        type Super = NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "KetchupViewerAppDelegate";
    }

    impl DeclaredClass for AppDelegate {
        type Ivars = Ivars;
    }

    unsafe impl AppDelegate {
        /// UIKit has launched: from now on this is the app delegate.
        #[method(launched:)]
        fn launched(&self, notification: &NSNotification) {
            let application = UIApplication::sharedApplication(MainThreadMarker::from(self));
            // SAFETY: on the main thread UIKit posts its launch on, with the
            // types UIKit declares; every value of the launch options is an
            // NSObject, and one is cast to NSURL only once it is one.
            let url = unsafe {
                application.setDelegate(Some(ProtocolObject::from_ref(self)));
                notification
                    .userInfo()
                    .and_then(|options| {
                        let key: &AnyObject = UIApplicationLaunchOptionsURLKey;
                        options.objectForKey(key)
                    })
                    .map(|url| Retained::cast::<NSObject>(url))
                    .filter(|url| url.is_kind_of::<NSURL>())
                    .map(|url| Retained::cast::<NSURL>(url))
            };
            if let Some(url) = url {
                self.keep(&url);
            }
        }
    }

    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl UIApplicationDelegate for AppDelegate {
        #[method(application:openURL:options:)]
        fn open_url(
            &self,
            _application: &UIApplication,
            url: &NSURL,
            _options: &NSDictionary<UIApplicationOpenURLOptionsKey, AnyObject>,
        ) -> bool {
            self.keep(url)
        }
    }
);

impl AppDelegate {
    /// Listens for UIKit's launch; the delegate must outlive the app, since
    /// neither UIKit nor the notification center keep it.
    pub fn install(documents: PathBuf, main_thread: MainThreadMarker) -> Retained<Self> {
        let this = main_thread.alloc::<Self>().set_ivars(Ivars {
            documents,
            last: RefCell::new(None),
        });
        // SAFETY: NSObject's init on a fresh instance, and `launched:` is a
        // method of this class taking the notification.
        unsafe {
            let this: Retained<Self> = msg_send_id![super(this), init];
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &this,
                sel!(launched:),
                Some(UIApplicationDidFinishLaunchingNotification),
                None,
            );
            this
        }
    }

    /// Moves the file at `url` into Documents/Inbox; whether it could.
    fn keep(&self, url: &NSURL) -> bool {
        // SAFETY: NSURL's own calls on a live NSURL.
        let path = unsafe { url.isFileURL().then(|| url.path()) }
            .flatten()
            .map(|path| PathBuf::from(path.to_string()));
        let Some(path) = path else {
            ketchup_rejection::dropped::log(format_args!("Open in brought no file: {url:?}"));
            return false;
        };
        let ivars = self.ivars();
        let now = std::time::Instant::now();
        if ivars
            .last
            .borrow()
            .as_ref()
            .is_some_and(|last| last.repeats(&path, now))
        {
            ketchup_rejection::dropped::log(format_args!(
                "Open in brought the same file again: {}; kept the first copy",
                path.display()
            ));
            crate::open_in::discard(&path, &ivars.documents);
            return true;
        }
        let last = crate::open_in::Last::of(&path, now);
        match crate::open_in::keep(&path, &ivars.documents) {
            Ok(kept) => {
                ketchup_rejection::dropped::log(format_args!(
                    "Open in brought {}, kept as {}",
                    path.display(),
                    kept.display()
                ));
                ivars.last.replace(last);
                true
            }
            Err(error) => {
                ketchup_rejection::dropped::log(format_args!(
                    "Keeping {} brought with Open in failed: {error}",
                    path.display()
                ));
                false
            }
        }
    }
}
