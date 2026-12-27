#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use agents::claude_code::Launcher;
use serde_json::json;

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
    )
    .with_read_cache(dir.path());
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
fn tr8929d_a_thousand_appended_lines_equal_a_fresh_full_read() {
    let mut f = fixture();
    let sidecar = shell_sidecar(&f);
    f.launcher = f.launcher.with_sidecar(sidecar);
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

/// Answers each `resolve` as `list.mjs` does, without a Node start per read; `fixture_over` keeps the
/// real one, so both name the same file.
fn shell_sidecar(f: &Fixture) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let dir = f.cwd.join("sidecar");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("list.mjs"), "").unwrap();
    let node = dir.join("node");
    let projects = f.path(0).parent().unwrap().display().to_string();
    std::fs::write(
        &node,
        format!(
            "#!/bin/sh\nwhile IFS= read -r line; do\n  id=${{line#*'\"sessionId\":\"'}}\n  printf '{{\"sdk\":\"fake\",\"path\":\"%s/%s.jsonl\"}}\\n' '{projects}' \"${{id%%'\"'*}}\"\ndone\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&node, std::fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

fn fixture_over(f: &Fixture) -> Fixture {
    let launcher = Launcher::new("unused", f.cwd.join("claude.json"), f.cwd.join("rup"), None)
        .with_read_cache(&f.cwd);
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
    let started = SystemTime::now();
    f.overview(1);
    f.launcher.printed_commands_at(&f.path(1)).unwrap();
    let overview = SystemTime::UNIX_EPOCH
        + Duration::from_secs(
            f.launcher
                .read_overview(&f.cwd, &id(1))
                .unwrap()
                .read_at
                .unwrap(),
        );
    let printed = f.launcher.printed_read_at(&f.path(1)).unwrap();
    assert!(overview + Duration::from_secs(1) >= started && printed >= started);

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

#[test]
fn tr8929g_a_restart_reads_after_the_offset_with_rup_in_a_read_only_folder() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().canonicalize().unwrap();
    let bin = cwd.join("bin");
    std::fs::create_dir(&bin).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o555)).unwrap();
    let data = cwd.join("data");
    let launch = |data: &std::path::Path| {
        Launcher::new("unused", cwd.join("claude.json"), bin.join("rup"), None)
            .with_read_cache(data)
    };
    let f = Fixture {
        _dir: tempfile::tempdir().unwrap(),
        cwd: cwd.clone(),
        launcher: launch(&data),
    };
    let filler = format!(
        "{}\n",
        json!({"type":"user","message":{"content":"x".repeat(1000)}})
    );
    f.write(
        1,
        &format!("{}{}", filler.repeat(100), reply(10, "```sh\nls\n```")),
    );
    f.overview(1);
    f.launcher.printed_changed_at(&id(1), &f.path(1)).unwrap();
    let line = reply(2000, "two");
    f.append(1, &line);
    let restarted = Fixture {
        _dir: tempfile::tempdir().unwrap(),
        cwd: cwd.clone(),
        launcher: launch(&data),
    };
    assert_eq!(restarted.overview(1)["used"], 2000);
    assert_eq!(
        restarted.launcher.overview_bytes_parsed(),
        line.len() as u64
    );
    assert_eq!(std::fs::read_dir(&bin).unwrap().count(), 0);
    assert!(std::fs::read_dir(data.join("reads")).unwrap().count() >= 2);
    let other = launch(&cwd.join("other"));
    other.read_overview(&cwd, &id(1)).unwrap();
    assert!(other.overview_bytes_parsed() > line.len() as u64);
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
}
