use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::Thread;

thread_local! {
    static HELD: Cell<bool> = const { Cell::new(false) };
}

pub(crate) struct Held {
    open: Arc<AtomicBool>,
    waiter: Thread,
}

pub(crate) fn held() -> bool {
    HELD.get()
}

#[expect(
    clippy::disallowed_methods,
    reason = "tokio holds a paused clock still only while a blocking task runs"
)]
pub(crate) fn hold() -> Held {
    let open = Arc::new(AtomicBool::new(true));
    let (ready, waiting) = mpsc::channel();
    let wait = Arc::clone(&open);
    tokio::task::spawn_blocking(move || {
        let _ = ready.send(std::thread::current());
        while wait.load(Ordering::Acquire) {
            std::thread::park();
        }
    });
    let waiter = waiting.recv().unwrap();
    HELD.set(true);
    Held { open, waiter }
}

impl Drop for Held {
    fn drop(&mut self) {
        HELD.set(false);
        self.open.store(false, Ordering::Release);
        self.waiter.unpark();
    }
}
