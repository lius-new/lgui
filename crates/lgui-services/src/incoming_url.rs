//! URLs the operating system hands to the running application.
//!
//! A registered URL scheme (for example `myapp://open?file=a.txt`) reaches an
//! application in different ways. On macOS the system sends an Apple event to
//! the running process, and also to a process it has just started, before the
//! application has had a chance to install anything. This service is the one
//! place an application asks for those URLs: a platform backend delivers every
//! URL it receives, and the application installs a handler.
//!
//! URLs that arrive while no handler is installed wait, in order, and are given
//! to the handler as soon as it is installed. The service does not parse,
//! validate or filter a URL: it is text from outside the process and the
//! application decides what it means and whether to trust it.
//!
//! Backends that have no such channel (the system starts a new process with the
//! URL as an argument instead) never deliver anything. An application reads its
//! arguments for those.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard},
};

use lgui_core::application::ApplicationContext;

/// Called with each URL, on whichever thread the backend delivers it. It must
/// not block; hand the URL to the application's own thread.
pub type IncomingUrlHandler = Arc<dyn Fn(String) + Send + Sync + 'static>;

/// The most URLs kept while no handler is installed. A newer URL beyond this is
/// dropped, so a source that floods the process cannot grow memory.
pub const MAX_PENDING_URLS: usize = 64;

#[derive(Default)]
struct State {
    pending: VecDeque<String>,
    handler: Option<IncomingUrlHandler>,
}

/// The queue between a backend that receives URLs and the application that
/// handles them. One instance is provided as an application resource when the
/// backend starts; see [`ServicesContextExt::incoming_urls`](crate::ServicesContextExt::incoming_urls).
#[derive(Default)]
pub struct IncomingUrls {
    state: Mutex<State>,
}

impl IncomingUrls {
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // Handlers run outside the lock, so it is never poisoned by one; this
        // only keeps the queue usable if code inside the lock ever panics.
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// Give a URL to the handler, or keep it until one is installed. Called by
    /// platform backends.
    pub fn deliver(&self, url: String) {
        let handler = {
            let mut state = self.state();
            match state.handler.clone() {
                Some(handler) => handler,
                None => {
                    if state.pending.len() < MAX_PENDING_URLS {
                        state.pending.push_back(url);
                    }
                    return;
                }
            }
        };
        // Outside the lock, so a handler may call back into the service.
        handler(url);
    }

    /// Install the handler, or with `None` remove it. URLs that arrived before
    /// are given to a new handler first, in the order they arrived, before this
    /// call returns. Removing the handler makes later URLs wait again.
    pub fn set_handler(&self, handler: Option<IncomingUrlHandler>) {
        let (waiting, handler) = {
            let mut state = self.state();
            state.handler = handler.clone();
            if handler.is_some() {
                (std::mem::take(&mut state.pending), handler)
            } else {
                (VecDeque::new(), None)
            }
        };
        if let Some(handler) = handler {
            for url in waiting {
                handler(url);
            }
        }
    }

    /// How many URLs are waiting for a handler.
    pub fn pending(&self) -> usize {
        self.state().pending.len()
    }
}

/// The service of this application, created and provided on first use. A
/// backend calls this before it starts receiving URLs, so the application and
/// the backend share one queue.
pub fn install(context: &ApplicationContext) -> Arc<IncomingUrls> {
    if let Some(existing) = context.try_resource::<IncomingUrls>() {
        return existing;
    }
    context.resources().provide(IncomingUrls::new());
    context
        .try_resource::<IncomingUrls>()
        .expect("the service was provided just above")
}

#[cfg(test)]
#[path = "incoming_url_test.rs"]
mod tests;
