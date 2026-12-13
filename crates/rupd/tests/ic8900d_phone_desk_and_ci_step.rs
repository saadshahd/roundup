#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

#[tokio::test(start_paused = true)]
async fn ic8900d_phone_desk_and_ci_step_read_only_on_a_signal() {
    let dir = tempfile::tempdir().unwrap();
    let (daemon, _watchers) = rupd::Daemon::open(dir.path()).unwrap();
    daemon.start_phone().await.unwrap();
    for _ in 0..6 {
        tokio::time::advance(Duration::from_secs(10)).await;
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
    }
    let reads: Vec<_> = rpc::busy::snapshot()
        .into_iter()
        .filter(|row| row.name == "ci_tap" || row.name.contains("rail"))
        .filter(|row| row.calls > 0)
        .map(|row| row.name)
        .collect();
    assert!(
        reads.is_empty(),
        "read in 60 s with no phone and no step: {reads:?}"
    );
}
