#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[path = "support/door_terminals.rs"]
#[allow(dead_code)]
mod door_terminals;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;
use door_terminals::order_child;

use std::path::Path;

use log::{Level, Log};
use rupd::daemon_log::{MAX_BYTES, open};
use serde_json::json;

fn emit(log: &dyn Log, level: Level, line: u32, text: &str) {
    log.log(
        &log::Record::builder()
            .level(level)
            .target("rupd")
            .file(Some("daemon_log.rs"))
            .line(Some(line))
            .args(format_args!("{text}"))
            .build(),
    );
}

fn files(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn s8888a_warn_reaches_rupd_log_and_rotation_keeps_one_file() {
    let dir = tempfile::tempdir().unwrap();
    let log = open(dir.path()).unwrap();
    emit(&log, Level::Warn, 1, "first warning");
    let text = std::fs::read_to_string(dir.path().join("rupd.log")).unwrap();
    assert!(
        text.contains("WARN") && text.contains("first warning"),
        "{text}"
    );

    let filler = "x".repeat(1000);
    for n in 0..(3 * MAX_BYTES / 1000) {
        emit(&log, Level::Warn, 2, &format!("{n} {filler}"));
    }
    log.flush();
    let mut names = files(dir.path());
    names.sort();
    assert_eq!(names.len(), 2, "{names:?}");
    let total: u64 = names
        .iter()
        .map(|name| std::fs::metadata(dir.path().join(name)).unwrap().len())
        .sum();
    assert!(total <= 2 * MAX_BYTES + 2000, "{total}");
}

#[tokio::test]
async fn s8888b_handled_failure_logs_below_error() {
    let (run, _caller) = order_child().await;
    std::fs::write(run.dir.path().join("order-effect-gate"), "refuse").unwrap();
    let err = run
        .user
        .request("agent.prompt", json!({"id":run.child,"text":"user steer"}))
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::NOT_ACCEPTED, "{err:?}");
    let text = std::fs::read_to_string(run.data.path().join("rupd.log")).unwrap();
    assert!(!text.contains("ERROR"), "{text}");
    assert!(text.contains("WARN") || text.contains("INFO"), "{text}");
    run.finish().await;
}

#[test]
fn s8888c_a_repeated_cause_logs_once_with_a_count() {
    let dir = tempfile::tempdir().unwrap();
    let log = open(dir.path()).unwrap();
    for _ in 0..1000 {
        emit(&log, Level::Warn, 7, "the same cause");
    }
    log.flush();
    let text = std::fs::read_to_string(dir.path().join("rupd.log")).unwrap();
    assert_eq!(text.lines().count(), 2, "{text}");
    assert!(text.lines().next().unwrap().ends_with("the same cause"));
    assert!(
        text.lines().nth(1).unwrap().contains("999 more times"),
        "{text}"
    );
}

#[tokio::test]
async fn s8888d_log_holds_ids_never_prompt_name_or_path() {
    let (run, _caller) = order_child().await;
    std::fs::write(run.dir.path().join("order-effect-gate"), "refuse").unwrap();
    let prompt = "distinctive-prompt-text-8888";
    let _ = run
        .user
        .request("agent.prompt", json!({"id":run.child,"text":prompt}))
        .await;
    let text = std::fs::read_to_string(run.data.path().join("rupd.log")).unwrap();
    let path = run.dir.path().to_string_lossy().into_owned();
    for secret in [prompt, "ordered child", "team", path.as_str()] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
    run.finish().await;
}
