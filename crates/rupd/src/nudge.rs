use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::mpsc;

#[derive(Clone)]
pub(crate) struct Nudge {
    tx: mpsc::Sender<()>,
    dropped: Arc<AtomicU64>,
}

pub(crate) fn nudge(capacity: usize) -> (Nudge, mpsc::Receiver<()>) {
    let (tx, rx) = mpsc::channel(capacity);
    let dropped = Arc::new(AtomicU64::new(0));
    (Nudge { tx, dropped }, rx)
}

impl Nudge {
    pub(crate) fn send(&self) {
        if matches!(
            self.tx.try_send(()),
            Err(mpsc::error::TrySendError::Full(()))
        ) {
            let total = self.dropped.fetch_add(1, Ordering::Relaxed) + 1;
            log::debug!("nudge: {total} dropped on a full channel");
        }
    }

    #[cfg(test)]
    pub(crate) fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn ern11665c_a_full_channel_counts_the_drop_and_the_owner_does_not_wait() {
        let (nudge, mut rx) = nudge(4);
        for _ in 0..10 {
            nudge.send();
        }
        assert_eq!(nudge.dropped(), 6);
        let mut read = 0;
        while rx.try_recv().is_ok() {
            read += 1;
        }
        assert_eq!(read, 4);
        nudge.send();
        assert_eq!(nudge.dropped(), 6);
        assert!(rx.recv().await.is_some());
    }
}
