use super::*;
use crate::tests::{ask, daemon_in};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rl11661a_a_ping_waits_for_the_rail_and_the_runs() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Arc::new(daemon_in(dir.path()));
    for rail in [true, false] {
        let (held, holding) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let holder = Arc::clone(&daemon);
        let thread = std::thread::spawn(move || {
            let locks = (
                rail.then(|| holder.agents.hold_rail()),
                (!rail).then(|| holder.agents.hold_runs()),
            );
            held.send(()).unwrap();
            let _ = released.recv();
            drop(locks);
        });
        holding.recv().unwrap();
        let asked = Arc::clone(&daemon);
        let mut ping = tokio::spawn(async move {
            ask(&asked, &json!({"id":1,"method":"daemon.ping"}).to_string()).await
        });
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(100), &mut ping)
                .await
                .is_err(),
            "a held lock (rail: {rail}) still answers"
        );
        drop(release);
        assert_eq!(ping.await.unwrap()["result"]["pong"], true);
        thread.join().unwrap();
    }
}
