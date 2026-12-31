use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::Thread;

thread_local! {
    static FROZEN: Cell<bool> = const { Cell::new(false) };
}

pub(crate) struct Frozen {
    open: Arc<AtomicBool>,
    waiter: Thread,
}

pub(crate) fn frozen() -> bool {
    FROZEN.get()
}

#[expect(
    clippy::disallowed_methods,
    reason = "tokio holds a paused clock still only while a blocking task runs"
)]
pub(crate) fn freeze() -> Frozen {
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
    FROZEN.set(true);
    Frozen { open, waiter }
}

impl Drop for Frozen {
    fn drop(&mut self) {
        FROZEN.set(false);
        self.open.store(false, Ordering::Release);
        self.waiter.unpark();
    }
}
