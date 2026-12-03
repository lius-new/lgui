//! Receives the URLs macOS sends to the running process as Apple events.
//!
//! When a registered scheme (`CFBundleURLTypes` in the bundle's Info.plist) is
//! opened, LaunchServices does not pass the URL as an argument. It starts the
//! application if needed and sends it a `GURL` Apple event, to the running
//! process as well as to a process it has just started. winit 0.30 does not
//! expose this, so the handler is registered here directly.
//!
//! The registration must exist before the event loop starts running: the event
//! for a launch caused by a URL is dispatched as the application finishes
//! launching, and one registered later is lost. [`register`] is therefore
//! called right after the event loop is built.

use std::sync::Arc;

use lgui_services::incoming_url::IncomingUrls;
use objc2::{
    AllocAnyThread, DefinedClass, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject},
    sel,
};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSString};

/// `kInternetEventClass` and `kAEGetURL`, both the four characters `GURL`.
const GET_URL_CLASS: u32 = u32::from_be_bytes(*b"GURL");
const GET_URL_ID: u32 = u32::from_be_bytes(*b"GURL");
/// `keyDirectObject`: the parameter that holds the URL.
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

struct Ivars {
    urls: Arc<IncomingUrls>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements, and the class does
    // not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "LguiIncomingUrlHandler"]
    #[ivars = Ivars]
    struct UrlEventHandler;

    impl UrlEventHandler {
        #[unsafe(method(handleGetURLEvent:withReplyEvent:))]
        fn handle_get_url_event(
            &self,
            event: &NSAppleEventDescriptor,
            _reply: &NSAppleEventDescriptor,
        ) {
            if let Some(url) = url_of(event) {
                self.ivars().urls.deliver(url);
            }
        }
    }
);

impl UrlEventHandler {
    fn new(urls: Arc<IncomingUrls>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Ivars { urls });
        // SAFETY: `NSObject`'s `init`, with the instance variables set.
        unsafe { msg_send![super(this), init] }
    }
}

/// The URL text of a `GURL` event, if it has one.
fn url_of(event: &NSAppleEventDescriptor) -> Option<String> {
    // SAFETY: `paramDescriptorForKeyword:` takes an `AEKeyword`, a four
    // character code stored in a `u32`, and returns a descriptor or nil.
    let parameter: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT] };
    let text: Retained<NSString> = parameter?.stringValue()?;
    Some(text.to_string())
}

/// Send every `GURL` event of this process to `urls`. Call on the main thread
/// after the event loop is built and before it runs.
pub(crate) fn register(urls: Arc<IncomingUrls>) {
    let handler = UrlEventHandler::new(urls);
    let manager = NSAppleEventManager::sharedAppleEventManager();
    let target: &AnyObject = &handler;
    // SAFETY: `target` implements the selector with the signature the manager
    // calls (descriptor, reply descriptor), and the class and event id are
    // four character codes.
    unsafe {
        let _: () = msg_send![
            &*manager,
            setEventHandler: target,
            andSelector: sel!(handleGetURLEvent:withReplyEvent:),
            forEventClass: GET_URL_CLASS,
            andEventID: GET_URL_ID
        ];
    }
    // The manager does not retain its handler, and the handler must live as
    // long as the process can receive events.
    std::mem::forget(handler);
}
