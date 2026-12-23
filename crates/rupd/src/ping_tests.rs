use super::*;
use crate::tests::{ask, daemon_in};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rl11661a_a_ping_waits_for_the_rail_and_the_runs() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = Arc::new(daemon_in(dir.path()));
    for rail in [true, false] {
        let (taken, taking) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let holder = Arc::clone(&daemon);
        let thread = std::thread::spawn(move || {
            let locks = (
                rail.then(|| holder.agents.hold_rail()),
                (!rail).then(|| holder.agents.hold_runs()),
            );
            taken.send(()).unwrap();
            let _ = released.recv();
            drop(locks);
        });
        taking.recv().unwrap();
        let asked = Arc::clone(&daemon);
        let mut ping = tokio::spawn(async move {
            ask(&asked, &json!({"id":1,"method":"daemon.ping"}).to_string()).await
        });
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(100), &mut ping)
                .await
                .is_err(),
            "a ping answers past a taken lock (rail: {rail})"
        );
        drop(release);
        assert_eq!(ping.await.unwrap()["result"]["pong"], true);
        thread.join().unwrap();
    }
}

#[test]
fn rl11661g_waiting_pings_hold_one_blocking_thread_and_no_worker() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .max_blocking_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let daemon = Arc::new(daemon_in(dir.path()));
    let locked = daemon.agents.hold_rail();
    let ask_in_task = |method: &'static str| {
        let asked = Arc::clone(&daemon);
        runtime
            .spawn(async move { ask(&asked, &json!({"id":1,"method":method}).to_string()).await })
    };
    let first = ask_in_task("daemon.ping");
    let pings: Vec<_> = (0..3).map(|_| ask_in_task("daemon.ping")).collect();
    std::thread::sleep(std::time::Duration::from_millis(100));
    first.abort();
    let late = ask_in_task("daemon.ping");
    let other = ask_in_task("daemon.methods");
    let (answered, answer) = std::sync::mpsc::channel();
    runtime.spawn(async move {
        let other = other.await.unwrap()["result"].is_array();
        agents::lane::unlaned().blocking(|| ()).await;
        answered.send(other).unwrap();
    });
    let answer = answer.recv_timeout(std::time::Duration::from_secs(5));
    let waiting = pings.iter().chain([&late]).all(|ping| !ping.is_finished());
    drop(locked);
    assert_eq!(
        answer,
        Ok(true),
        "waiting pings hold the worker or the spare blocking thread"
    );
    assert!(waiting, "a ping answers past the locked Rail");
    for ping in pings.into_iter().chain([late]) {
        assert_eq!(runtime.block_on(ping).unwrap()["result"]["pong"], true);
    }
}
