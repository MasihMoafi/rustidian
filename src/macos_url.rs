//! macOS delivers `obsidian://` and `rustidian://` links as `kAEGetURL` Apple
//! Events. Queue each URL for the window's next pass.

use std::sync::{Mutex, OnceLock};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, define_class, msg_send, sel};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSObject, NSObjectProtocol};

/// Four-character codes: `kInternetEventClass`, `kAEGetURL`, `keyDirectObject`.
const INTERNET_EVENT_CLASS: u32 = u32::from_be_bytes(*b"GURL");
const AE_GET_URL: u32 = u32::from_be_bytes(*b"GURL");
const KEY_DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());
static WAKER: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "RustidianURLHandler"]
    struct UrlHandler;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for UrlHandler {}

    impl UrlHandler {
        // SAFETY: the selector and signature match `NSAppleEventManager`.
        #[unsafe(method(handleGetURLEvent:withReplyEvent:))]
        fn handle_get_url(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            crate::phase_log::mark(&format!(
                "apple_event {:08x} {:08x}",
                event.eventClass(),
                event.eventID()
            ));
            let Some(descriptor) = event.paramDescriptorForKeyword(KEY_DIRECT_OBJECT) else {
                return;
            };
            let Some(url) = descriptor.stringValue() else {
                return;
            };
            let url = url.to_string();
            crate::phase_log::mark(&format!("url_received {url}"));
            push(url);
        }
    }
);

impl UrlHandler {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        // SAFETY: `NSObject`'s `init` takes and returns the allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

/// Log the event class and id of every URL Apple Event, plus the URL.
fn push(url: String) {
    if let Ok(mut pending) = PENDING.lock() {
        pending.push(url);
    }
    if let Some(waker) = WAKER.get() {
        waker();
    }
}

/// Install the handler for `kAEGetURL` Apple Events. Call once on the main
/// thread before the event loop runs.
pub fn install() {
    let handler = UrlHandler::new();
    // SAFETY: the handler is a valid Objective-C object of our own class.
    let any: &AnyObject = unsafe { &*(&*handler as *const UrlHandler as *const AnyObject) };
    let manager = NSAppleEventManager::sharedAppleEventManager();
    // SAFETY: the handler implements `handleGetURLEvent:withReplyEvent:`.
    unsafe {
        manager.setEventHandler_andSelector_forEventClass_andEventID(
            any,
            sel!(handleGetURLEvent:withReplyEvent:),
            INTERNET_EVENT_CLASS,
            AE_GET_URL,
        );
    }
    // The manager does not retain its handler; keep it for the process lifetime.
    std::mem::forget(handler);
}

/// Ask the window to repaint when a URL arrives, so it is taken promptly.
pub fn set_waker(waker: impl Fn() + Send + Sync + 'static) {
    let _ = WAKER.set(Box::new(waker));
}

/// Take the URLs that arrived since the last pass.
pub fn take_pending() -> Vec<String> {
    PENDING
        .lock()
        .map(|mut pending| std::mem::take(&mut *pending))
        .unwrap_or_default()
}
