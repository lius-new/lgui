use super::*;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

fn collector() -> (IncomingUrlHandler, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    (Arc::new(move |url| sink.lock().unwrap().push(url)), seen)
}

#[test]
fn urls_wait_for_a_handler_and_arrive_in_order() {
    let urls = IncomingUrls::new();
    urls.deliver("app://one".into());
    urls.deliver("app://two".into());
    assert_eq!(urls.pending(), 2);

    let (handler, seen) = collector();
    urls.set_handler(Some(handler));

    assert_eq!(*seen.lock().unwrap(), ["app://one", "app://two"]);
    assert_eq!(urls.pending(), 0);

    urls.deliver("app://three".into());
    assert_eq!(seen.lock().unwrap().last().unwrap(), "app://three");
}

#[test]
fn a_removed_handler_makes_later_urls_wait_again() {
    let urls = IncomingUrls::new();
    let (handler, seen) = collector();
    urls.set_handler(Some(handler));
    urls.set_handler(None);

    urls.deliver("app://late".into());
    assert!(seen.lock().unwrap().is_empty());
    assert_eq!(urls.pending(), 1);

    let (next, next_seen) = collector();
    urls.set_handler(Some(next));
    assert_eq!(*next_seen.lock().unwrap(), ["app://late"]);
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn waiting_urls_are_bounded() {
    let urls = IncomingUrls::new();
    for index in 0..MAX_PENDING_URLS + 10 {
        urls.deliver(format!("app://{index}"));
    }
    assert_eq!(urls.pending(), MAX_PENDING_URLS);

    let (handler, seen) = collector();
    urls.set_handler(Some(handler));
    let seen = seen.lock().unwrap();
    // The oldest are kept: they are the ones the process was started for.
    assert_eq!(seen.len(), MAX_PENDING_URLS);
    assert_eq!(seen.first().unwrap(), "app://0");
}

#[test]
fn a_handler_may_call_back_into_the_service() {
    let urls = Arc::new(IncomingUrls::new());
    let count = Arc::new(AtomicUsize::new(0));
    let handler: IncomingUrlHandler = {
        let urls = Arc::clone(&urls);
        let count = Arc::clone(&count);
        Arc::new(move |_| {
            count.fetch_add(1, Ordering::SeqCst);
            // Would deadlock if the lock were held while the handler runs.
            let _ = urls.pending();
        })
    };
    urls.set_handler(Some(handler));
    urls.deliver("app://x".into());
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[test]
fn a_panicking_handler_does_not_stop_the_service() {
    let urls = Arc::new(IncomingUrls::new());
    urls.set_handler(Some(Arc::new(|_| panic!("handler failed"))));
    let result = {
        let urls = Arc::clone(&urls);
        std::thread::spawn(move || urls.deliver("app://boom".into())).join()
    };
    assert!(result.is_err());

    urls.set_handler(None);
    urls.deliver("app://after".into());
    assert_eq!(urls.pending(), 1);
}

#[test]
fn urls_from_several_threads_are_all_seen() {
    let urls = Arc::new(IncomingUrls::new());
    let (handler, seen) = collector();
    urls.set_handler(Some(handler));
    let threads: Vec<_> = (0..4)
        .map(|thread| {
            let urls = Arc::clone(&urls);
            std::thread::spawn(move || {
                for index in 0..10 {
                    urls.deliver(format!("app://{thread}/{index}"));
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(seen.lock().unwrap().len(), 40);
}
