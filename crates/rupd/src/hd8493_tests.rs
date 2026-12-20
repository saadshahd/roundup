//! HD8493: a Daemon counts what it did and writes a stack sample when it stays hot.
use std::time::{Duration, Instant};

use super::*;
use crate::dcl5_tests::call;
use crate::hot::{Heat, render, tick};

fn row(name: &str) -> Option<contracts::BusyRow> {
    rpc::busy::snapshot()
        .into_iter()
        .find(|row| row.name == name)
}

fn calls(name: &str) -> u64 {
    row(name).map_or(0, |row| row.calls)
}

#[tokio::test]
async fn hd8493a_router_counts_calls_and_busy_time() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = crate::tests::daemon_in(dir.path());
    let (before_ping, before_methods) = (calls("daemon.ping"), calls("daemon.methods"));
    for _ in 0..3 {
        call(&daemon, "daemon.ping", Value::Null).await;
    }
    for _ in 0..2 {
        call(&daemon, "daemon.methods", Value::Null).await;
    }
    let rows: Vec<contracts::BusyRow> =
        serde_json::from_value(call(&daemon, "daemon.busy", Value::Null).await).unwrap();
    let read = |name: &str| rows.iter().find(|row| row.name == name).unwrap().clone();
    assert_eq!(read("daemon.ping").calls, before_ping + 3);
    assert_eq!(read("daemon.methods").calls, before_methods + 2);
    assert!(read("daemon.ping").wall_ms > 0.0 && read("daemon.methods").wall_ms > 0.0);
    assert_eq!(read("daemon.ping").kind, contracts::BusyKind::Method);
    assert!(calls("daemon.busy") >= 1, "the read counts itself");
}

#[tokio::test]
async fn hd8493a_a_name_the_router_does_not_know_is_not_counted() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = crate::tests::daemon_in(dir.path());
    let reply = crate::tests::ask(&daemon, r#"{"id":1,"method":"hd8493.made.up"}"#).await;
    assert!(reply.get("error").is_some());
    assert!(row("hd8493.made.up").is_none());
}

/// Each pass of the Daemon, run by its own watchers on a paused clock: the clock pass at once,
/// the digest pass and the Rail pass after their periods.
#[tokio::test(start_paused = true)]
async fn hd8493b_each_pass_adds_one_to_its_count() {
    let dir = tempfile::tempdir().unwrap();
    let (daemon, watchers) = Daemon::open(dir.path()).unwrap();
    daemon.watch(watchers);
    // Any Message call starts the clock pass.
    crate::tests::ask(
        &daemon,
        r#"{"id":1,"method":"message.list","params":{"to":"1"}}"#,
    )
    .await;
    let passes = ["push_once", "tell_changes", "push_flush", "sweep"];
    let settle = || async {
        tokio::task::spawn_blocking(|| std::thread::sleep(Duration::from_millis(200)))
            .await
            .unwrap();
    };
    // The push clock lets a burst of events settle for 100 ms before its pass.
    settle().await;
    tokio::time::advance(Duration::from_millis(150)).await;
    settle().await;
    let before: Vec<u64> = passes.iter().map(|name| calls(name)).collect();
    assert!(
        before[2] >= 1 && before[3] >= 1,
        "the clock pass ran: {before:?}"
    );
    settle().await;
    assert_eq!(
        before,
        passes.iter().map(|name| calls(name)).collect::<Vec<_>>(),
        "a pass that does not run adds nothing"
    );
    tokio::time::advance(Duration::from_secs(31)).await;
    settle().await;
    assert_eq!(
        calls("push_once"),
        before[0],
        "RC8901h: no 30 s digest rebuild runs when nothing changed"
    );
    // Drive `push_once` with one event; `tell_changes` already ran on its 30 s period.
    daemon.bus.emit(
        Actor::daemon(),
        contracts::EventData::TodoDeleted(contracts::todo::TodoId { id: 999_999 }),
    );
    settle().await;
    for (name, was) in passes[..2].iter().zip(&before) {
        // A digest pass asks the Rail pass to read again (U6243a), so the Rail pass runs once more.
        let ran = calls(name) - was;
        assert!(
            if *name == "push_once" {
                ran == 1
            } else {
                ran >= 1
            },
            "{name} ran {ran}"
        );
        assert!(row(name).unwrap().wall_ms > 0.0, "{name}");
        assert_eq!(row(name).unwrap().kind, contracts::BusyKind::Pass);
    }
}

fn at(base: Instant, secs: u64) -> Instant {
    base + Duration::from_secs(secs)
}

#[test]
fn hd8493d_threshold_is_a_pure_function_of_readings() {
    let t0 = Instant::now();
    let mut heat = Heat::default();
    assert!(!heat.observe(at(t0, 0), 90.0), "the window has just opened");
    assert!(!heat.observe(at(t0, 59), 90.0), "under 60 s above");
    assert!(heat.observe(at(t0, 60), 90.0), "60 s above");

    let mut heat = Heat::default();
    heat.observe(at(t0, 0), 90.0);
    assert!(!heat.observe(at(t0, 30), 30.0), "30% is not above 30%");
    assert!(!heat.observe(at(t0, 60), 90.0), "a dip restarts the window");
    assert!(heat.observe(at(t0, 120), 90.0));

    let mut heat = Heat::default();
    heat.observe(at(t0, 0), 90.0);
    assert!(heat.observe(at(t0, 60), 90.0));
    assert!(
        !heat.observe(at(t0, 60 + 1799), 90.0),
        "inside 30 min of the last"
    );
    assert!(
        heat.observe(at(t0, 60 + 1800), 90.0),
        "exactly 30 min later"
    );
}

#[test]
fn hd8493d_hot_window_writes_one_file_and_the_cooldown_none() {
    let dir = tempfile::tempdir().unwrap();
    let t0 = Instant::now();
    let mut heat = Heat::default();
    let mut captures = 0;
    let hot = |secs, heat: &mut Heat, captures: &mut u32| {
        tick(heat, at(t0, secs), 95.0, dir.path(), secs, || {
            *captures += 1;
            Ok(render(
                "U-U-I-D",
                0x1000,
                &[("main".into(), 3, vec![0x1010, 0x1020])],
            ))
        })
    };
    assert!(hot(0, &mut heat, &mut captures).is_none());
    let written = hot(60, &mut heat, &mut captures).expect("hot for the window");
    assert!(
        hot(120, &mut heat, &mut captures).is_none(),
        "inside the cool-down"
    );
    assert_eq!(captures, 1);
    let files: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(files.len(), 1);
    assert!(
        std::fs::read_to_string(written)
            .unwrap()
            .contains("thread main 3 0x1010 0x1020")
    );

    let failing = tempfile::tempdir().unwrap();
    let mut heat = Heat::default();
    for secs in [0, 60, 61] {
        let made = tick(&mut heat, at(t0, secs), 95.0, failing.path(), 1, || {
            Err(std::io::Error::other("no stack"))
        });
        assert!(made.is_none());
    }
    assert_eq!(std::fs::read_dir(failing.path()).unwrap().count(), 0);
    assert!(
        tick(
            &mut heat,
            at(t0, 60 + 1800),
            95.0,
            failing.path(),
            2,
            || Ok("x".into())
        )
        .is_some(),
        "a failed capture started the cool-down and it ends"
    );
}

#[test]
fn hd8493e_sample_file_names_the_running_build_uuid() {
    let (uuid, load) = crate::hot::running_image();
    let text = render(&uuid, load, &[]);
    assert_eq!(text.lines().next().unwrap(), format!("uuid {uuid}"));
    #[cfg(target_os = "macos")]
    assert_eq!(uuid.len(), 36, "a Mach-O build UUID: {uuid}");
}

fn series(heat: &mut Heat, t0: Instant, percent: impl Fn(u64) -> f64) -> Vec<u64> {
    (0..=60u64)
        .map(|i| i * 5)
        .filter(|secs| heat.observe(at(t0, *secs), percent(*secs)))
        .collect()
}

#[test]
fn cb8787d_an_alternating_series_writes_one_sample() {
    let dir = tempfile::tempdir().unwrap();
    let t0 = Instant::now();
    let mut heat = Heat::default();
    let mut files = 0;
    for i in 0..=60u64 {
        let secs = i * 5;
        let percent = if (secs / 5) % 2 == 0 { 80.0 } else { 5.0 };
        let made = tick(&mut heat, at(t0, secs), percent, dir.path(), secs, || {
            Ok("x".into())
        });
        files += usize::from(made.is_some());
    }
    assert_eq!(files, 1);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn cb8787d_a_quiet_or_one_burst_series_writes_none() {
    let t0 = Instant::now();
    assert!(series(&mut Heat::default(), t0, |_| 5.0).is_empty());
    let burst = |secs| if secs <= 5 { 100.0 } else { 0.0 };
    assert!(series(&mut Heat::default(), t0, burst).is_empty());
}

#[test]
fn cb8787d_both_rules_write_one_sample() {
    let t0 = Instant::now();
    let due = series(&mut Heat::default(), t0, |_| 90.0);
    assert_eq!(due, vec![60]);
}

#[test]
fn pq11081b_the_hot_reading_lands_beside_the_socket_the_shim_reads() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    crate::hot::publish(socket.parent().unwrap(), 650.4);
    let seen = std::fs::read_to_string(socket.with_file_name(crate::hot::HOT_READING)).unwrap();
    assert_eq!(seen, "650");
    crate::hot::publish(dir.path(), 3.0);
    assert!(!dir.path().join(crate::hot::HOT_READING).exists());
}

#[test]
fn pq11081b_the_daemon_publishes_its_cpu_where_the_shim_reads_it() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let reading = socket.with_file_name(crate::hot::HOT_READING);
    crate::hot::publish(socket.parent().unwrap(), 650.4);
    assert_eq!(std::fs::read_to_string(&reading).unwrap(), "650");
    crate::hot::publish(socket.parent().unwrap(), 5.0);
    assert!(!reading.exists(), "a calm Daemon withdraws the reading");
}
