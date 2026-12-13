#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use agents::claude_code::Launcher;
use serde_json::json;
use tokio::sync::Notify;

struct Fixture {
    _dir: tempfile::TempDir,
    cwd: PathBuf,
    launcher: Launcher,
}

fn id(n: usize) -> String {
    format!("{n:08}-1111-1111-1111-111111111111")
}

fn reply(used: u64, text: &str) -> String {
    format!(
        "{}\n",
        json!({"type":"assistant","message":{"usage":{"input_tokens":used},"model":"claude-opus-5-5",
            "content":[{"type":"text","text":text}]}})
    )
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().canonicalize().unwrap();
    let launcher = Launcher::new(
        "unused",
        dir.path().join("claude.json"),
        dir.path().join("rup"),
        None,
    );
    Fixture {
        _dir: dir,
        cwd,
        launcher,
    }
}

impl Fixture {
    fn path(&self, n: usize) -> PathBuf {
        let project: String = self
            .cwd
            .to_string_lossy()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        self.cwd
            .join("projects")
            .join(project)
            .join(format!("{}.jsonl", id(n)))
    }

    fn write(&self, n: usize, text: &str) {
        let path = self.path(n);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let staged = path.with_extension("new");
        std::fs::write(&staged, text).unwrap();
        std::fs::rename(staged, path).unwrap();
    }

    fn append(&self, n: usize, text: &str) {
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(self.path(n))
            .unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }

    fn overview(&self, n: usize) -> serde_json::Value {
        let mut overview =
            serde_json::to_value(self.launcher.read_overview(&self.cwd, &id(n)).unwrap()).unwrap();
        overview.as_object_mut().unwrap().remove("read_at");
        overview
    }
}

async fn kept(f: &Fixture, n: usize) -> Arc<Notify> {
    let moved = Arc::new(Notify::new());
    let announce = Arc::clone(&moved);
    f.launcher
        .keep_overview(&f.cwd, &id(n), move || announce.notify_one());
    tokio::time::timeout(Duration::from_secs(5), moved.notified())
        .await
        .expect("the first read is announced");
    moved
}

async fn announced(moved: &Notify) {
    tokio::time::timeout(Duration::from_secs(5), moved.notified())
        .await
        .expect("the change is announced");
}

#[tokio::test(flavor = "multi_thread")]
async fn tr8929a_a_signal_reads_only_bytes_after_the_stored_offset() {
    let f = fixture();
    f.write(1, &reply(10, "one"));
    let moved = kept(&f, 1).await;
    let before = f.launcher.overview_bytes_parsed();
    let next = reply(2000, "two");
    f.append(1, &next);
    announced(&moved).await;
    assert_eq!(
        f.launcher.overview_bytes_parsed() - before,
        next.len() as u64
    );
    assert_eq!(f.launcher.cached_overview(&id(1)).unwrap().used, Some(2000));
}

#[tokio::test(flavor = "multi_thread")]
async fn tr8929a_a_replaced_transcript_is_read_whole_once() {
    let f = fixture();
    f.write(1, &format!("{}{}", reply(10, "one"), reply(20, "two")));
    let moved = kept(&f, 1).await;
    let before = f.launcher.overview_bytes_parsed();
    let replacement = reply(5, "new");
    f.write(1, &replacement);
    announced(&moved).await;
    assert_eq!(
        f.launcher.overview_bytes_parsed() - before,
        replacement.len() as u64
    );
}

#[tokio::test(flavor = "current_thread")]
async fn tr8929b_ten_idle_agents_read_zero_bytes_in_ten_minutes() {
    let f = fixture();
    for n in 0..10 {
        f.write(n, &reply(10, "idle"));
    }
    for n in 0..10 {
        kept(&f, n).await;
    }
    let before = f.launcher.overview_bytes_parsed();
    tokio::time::pause();
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(f.launcher.overview_bytes_parsed(), before);
}

#[test]
fn tr8929c_a_line_costs_the_same_in_100_mb_and_1_mb() {
    let f = fixture();
    let filler = format!(
        "{}\n",
        json!({"type":"user","message":{"content":"x".repeat(1000)}})
    );
    f.write(1, &filler.repeat(1_000));
    f.write(2, &filler.repeat(100_000));
    f.overview(1);
    f.overview(2);
    let line = reply(7, "appended");
    let mut cost = Vec::new();
    for n in [1, 2] {
        let before = f.launcher.overview_bytes_parsed();
        f.append(n, &line);
        f.overview(n);
        cost.push(f.launcher.overview_bytes_parsed() - before);
    }
    assert_eq!(cost, [line.len() as u64; 2]);
}

#[test]
fn tr8929c_a_restart_reads_only_after_the_stored_offset() {
    let f = fixture();
    let filler = format!(
        "{}\n",
        json!({"type":"user","message":{"content":"x".repeat(1000)}})
    );
    f.write(1, &format!("{}{}", filler.repeat(1_000), reply(10, "one")));
    let before = f.overview(1);
    let restarted = fixture_over(&f);
    let line = reply(2000, "two");
    f.append(1, &line);
    let after = restarted.overview(1);
    assert_eq!(
        restarted.launcher.overview_bytes_parsed(),
        line.len() as u64
    );
    assert_eq!(after["used"], 2000);
    assert_eq!(before["used"], 10);
}

#[test]
fn tr8929d_a_thousand_appended_lines_equal_a_fresh_full_read() {
    let f = fixture();
    for n in 0..10 {
        f.write(n, &reply(1, "```sh\nstart\n```"));
        f.overview(n);
    }
    for line in 0..1000_usize {
        let n = (line * 7 + line / 3) % 10;
        let text = if line % 5 == 0 {
            format!("```sh\ncmd {line}\n```")
        } else {
            format!("line {line}")
        };
        f.append(n, &reply(line as u64 + 2, &text));
        if line % 4 == 0 {
            f.overview(n);
            f.launcher.printed_changed_at(&id(n), &f.path(n)).unwrap();
        }
    }
    let fresh = fixture_over(&f);
    for n in 0..10 {
        assert_eq!(f.overview(n), fresh.overview(n), "agent {n} overview");
        assert_eq!(
            f.launcher.printed_commands_at(&f.path(n)).unwrap(),
            fresh.launcher.printed_commands_at(&f.path(n)).unwrap(),
            "agent {n} printed commands"
        );
    }
}

fn fixture_over(f: &Fixture) -> Fixture {
    let launcher = Launcher::new("unused", f.cwd.join("claude.json"), f.cwd.join("rup"), None);
    Fixture {
        _dir: tempfile::tempdir().unwrap(),
        cwd: f.cwd.clone(),
        launcher,
    }
}

#[test]
fn tr8929e_a_copy_carries_the_time_of_its_read() {
    let f = fixture();
    f.write(1, &reply(10, "```sh\nls\n```"));
    assert_eq!(f.launcher.overview_read_at(&id(1)), None);
    let started = SystemTime::now();
    f.overview(1);
    f.launcher.printed_commands_at(&f.path(1)).unwrap();
    let overview = f.launcher.overview_read_at(&id(1)).unwrap();
    let printed = f.launcher.printed_read_at(&f.path(1)).unwrap();
    assert!(overview >= started && printed >= started);

    let secs = |at: SystemTime| at.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
    let sent = f.launcher.read_overview(&f.cwd, &id(1)).unwrap();
    assert_eq!(sent.read_at, Some(secs(overview)));
    let (_, told) = f
        .launcher
        .printed_changed_at(&id(1), &f.path(1))
        .unwrap()
        .unwrap();
    assert_eq!(told, Some(secs(printed)));
}

#[tokio::test(flavor = "current_thread")]
async fn tr8929b_no_transcript_timer_is_armed_when_idle() {
    let f = fixture();
    for n in 0..10 {
        f.write(n, &reply(10, "idle"));
    }
    for n in 0..10 {
        kept(&f, n).await;
    }
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(601)).await;
    assert_eq!(
        tokio::runtime::Handle::current()
            .metrics()
            .num_alive_tasks(),
        0
    );
}
