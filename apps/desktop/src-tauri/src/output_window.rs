//! X14 clause 10: every Terminal, Bubble and Project shares the App's main thread and the webview's
//! one script thread, so no Terminal's output may outrun what the webview has parsed. Each selected
//! Terminal keeps at most `TERMINAL_BYTES` sent but not yet consumed, and all of them together at most
//! `APP_BYTES`; past either, its relay waits, and the Daemon tells only that Terminal's stream it
//! lagged (`terminal.gap`), so the App fetches its screen once it catches up.

use crate::Unpoisoned as _;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use tokio::sync::Semaphore;

/// Below the 1 MiB the webview buffers for one Terminal (`MAX_BUFFERED_BYTES` in
/// `apps/desktop/src/terminal/stream.ts`), so a relayed byte is never dropped there.
pub(crate) const TERMINAL_BYTES: usize = 512 * 1024;

/// Eight Terminals at their full window before any of them waits on the others.
pub(crate) const APP_BYTES: usize = 8 * TERMINAL_BYTES;

/// The App's share of unconsumed output, which every Terminal's window draws from.
pub(crate) fn app_window() -> Arc<Semaphore> {
    Arc::new(Semaphore::new(APP_BYTES))
}

/// One selected Terminal's output sent to the webview and not yet consumed.
pub(crate) struct Window {
    app: Arc<Semaphore>,
    terminal: Semaphore,
    /// Each admitted run of bytes: the stream offset it ends at and the credit it holds.
    unconsumed: Mutex<VecDeque<(u64, usize)>>,
}

impl Window {
    pub(crate) fn new(app: Arc<Semaphore>) -> Self {
        Self {
            app,
            terminal: Semaphore::new(TERMINAL_BYTES),
            unconsumed: Mutex::new(VecDeque::new()),
        }
    }

    /// Waits until `len` more bytes, ending at stream offset `end`, fit in this Terminal's window
    /// and then in the App's; a run longer than a window holds the whole window.
    pub(crate) async fn admit(&self, end: u64, len: usize) {
        let credit = len.min(TERMINAL_BYTES);
        let Ok(permits) = u32::try_from(credit) else {
            return;
        };
        // Neither semaphore is ever closed, so both acquisitions only wait.
        if let Ok(held) = self.terminal.acquire_many(permits).await {
            held.forget();
        }
        if let Ok(held) = self.app.acquire_many(permits).await {
            held.forget();
        }
        self.unconsumed.lock().unpoisoned().push_back((end, credit));
    }

    /// The webview let go of every byte below `offset`: their credit returns to both windows.
    pub(crate) fn consumed(&self, offset: u64) {
        let mut unconsumed = self.unconsumed.lock().unpoisoned();
        while let Some(&(end, credit)) = unconsumed.front()
            && end <= offset
        {
            unconsumed.pop_front();
            self.terminal.add_permits(credit);
            self.app.add_permits(credit);
        }
    }
}

impl Drop for Window {
    /// A released selection hands back to the App whatever its webview never consumed.
    fn drop(&mut self) {
        let held: usize = self
            .unconsumed
            .lock()
            .unpoisoned()
            .drain(..)
            .map(|(_, credit)| credit)
            .sum();
        self.app.add_permits(held);
    }
}
