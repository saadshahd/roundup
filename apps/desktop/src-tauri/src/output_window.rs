use crate::Unpoisoned as _;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use tokio::sync::Semaphore;

pub(crate) const TERMINAL_BYTES: usize = 512 * 1024;

pub(crate) const APP_BYTES: usize = 8 * TERMINAL_BYTES;

pub(crate) fn app_window() -> Arc<Semaphore> {
    Arc::new(Semaphore::new(APP_BYTES))
}

pub(crate) struct Window {
    app: Arc<Semaphore>,
    terminal: Semaphore,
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

    pub(crate) async fn admit(&self, end: u64, len: usize) {
        let credit = len.min(TERMINAL_BYTES);
        let Ok(permits) = u32::try_from(credit) else {
            return;
        };
        if let Ok(granted) = self.terminal.acquire_many(permits).await {
            granted.forget();
        }
        if let Ok(granted) = self.app.acquire_many(permits).await {
            granted.forget();
        }
        self.unconsumed.lock().unpoisoned().push_back((end, credit));
    }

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
    fn drop(&mut self) {
        let granted: usize = self
            .unconsumed
            .lock()
            .unpoisoned()
            .drain(..)
            .map(|(_, credit)| credit)
            .sum();
        self.app.add_permits(granted);
    }
}
