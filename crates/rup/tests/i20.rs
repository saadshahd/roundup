#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::Arc;
use std::time::Duration;

use tokio::net::UnixListener;

struct Project {
    dir: tempfile::TempDir,
    socket: PathBuf,
}

fn start_daemon() -> Project {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let (daemon, watchers) = rupd::Daemon::open(&dir.path().join(".roundup")).unwrap();
    tokio::spawn(rupd::serve(
        UnixListener::bind(&socket).unwrap(),
        Arc::new(daemon),
        watchers,
    ));
    Project { dir, socket }
}

async fn rup(project: &Project, args: &[&str]) -> Output {
    let home: &Path = project.dir.path();
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_rup"));
    command
        .args(args)
        .env("HOME", home)
        .env("RUPD_SOCKET", &project.socket)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    tokio::time::timeout(Duration::from_secs(20), command.output())
        .await
        .unwrap()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8(out.stderr.clone()).unwrap()
}

#[tokio::test]
async fn i20_ping_takes_json_after_the_command() {
    let project = start_daemon();
    let after = rup(&project, &["ping", "--json"]).await;
    let before = rup(&project, &["--json", "ping"]).await;
    assert_eq!(after.status.code(), Some(0), "{}", stderr(&after));
    assert_eq!(stdout(&after), stdout(&before));
    let printed: serde_json::Value = serde_json::from_str(&stdout(&after)).unwrap();
    assert_eq!(printed["result"]["pong"], true);
}

#[tokio::test]
async fn i20_every_listed_top_level_command_is_known() {
    let project = start_daemon();
    let help = stdout(&rup(&project, &["--help"]).await);
    let listed: Vec<&str> = help
        .lines()
        .skip_while(|line| !line.starts_with("commands"))
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter(|line| line.starts_with("  ") && !line.starts_with("   "))
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert!(
        listed.contains(&"ping") && listed.contains(&"busy"),
        "{listed:?}"
    );
    for name in listed {
        let out = rup(&project, &[name]).await;
        assert!(
            !stderr(&out).contains("unknown command"),
            "{name}: {}",
            stderr(&out)
        );
    }
}

#[tokio::test]
async fn i20_json_after_a_hook_command_is_still_bad_usage() {
    let project = start_daemon();
    for name in ["mcp", "signal", "context", "permission", "agy-approve"] {
        let out = rup(&project, &[name, "--json"]).await;
        assert_eq!(out.status.code(), Some(2), "{name}: {}", stderr(&out));
    }
}

#[tokio::test]
async fn i20_spawn_help_names_the_scout_engines() {
    let project = start_daemon();
    for args in [["help", "agent", "spawn"], ["agent", "spawn", "--help"]] {
        let out = rup(&project, &args).await;
        let text = format!("{}{}", stdout(&out), stderr(&out));
        assert!(
            text.contains("`--scout` runs on claude-code only"),
            "{text}"
        );
        assert!(text.contains("Project's default engine"), "{text}");
    }
}
