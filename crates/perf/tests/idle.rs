#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::time::Duration;

use perf::measure::idle_window;
use rusqlite::Connection;

#[tokio::test]
#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
async fn ip7168c_the_idle_window_sees_a_write_and_the_cpu() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("project.db");
    let writer = Connection::open(&db).unwrap();
    writer
        .execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t (n INTEGER);")
        .unwrap();
    let pid = std::process::id();

    let quiet = idle_window(pid, &db, Duration::from_millis(200))
        .await
        .unwrap();
    assert!(!quiet.wrote);

    let commit = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        writer.execute("INSERT INTO t VALUES (1)", []).unwrap();
    });
    let busy = idle_window(pid, &db, Duration::from_millis(500))
        .await
        .unwrap();
    commit.join().unwrap();

    assert!(busy.wrote);
    assert!(busy.cpu_percent.is_finite() && busy.cpu_percent >= 0.0);
}
