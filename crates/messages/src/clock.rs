use super::*;

pub(crate) fn spawn_push_clock(inner: std::sync::Weak<Inner>, work: Arc<tokio::sync::Notify>) {
    tokio::spawn(async move {
        loop {
            settle().await;
            let Some(inner) = inner.upgrade() else {
                break;
            };
            let due = Messages {
                inner: Arc::clone(&inner),
            }
            .clock_pass()
            .await;
            #[cfg(test)]
            let _ = inner.completed.send("clock");
            let clock = Arc::clone(&inner.clock);
            drop(inner);
            match due {
                Some(due) => tokio::select! {
                    () = agents::wait_for_clock(|| clock(), due) => {}
                    () = work.notified() => {}
                },
                None => work.notified().await,
            }
        }
    });
}

async fn settle() {
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
}
