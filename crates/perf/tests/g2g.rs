//! G2g: a release spawn is measured from the call to Claude Code's first frame (`scenarios/worktrees.md`).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use perf::spawn::{Run, Sample};

fn built(name: &str) -> PathBuf {
    let bin = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join(name);
    assert!(bin.is_file(), "build {name} before running G2g");
    bin
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn sample(stages: &[(&str, f64)], claude_start: f64) -> Sample {
    Sample {
        stages: stages.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect(),
        claude_start,
    }
}

#[test]
fn g2g_the_spawn_run_starts_ten_agents_per_mode() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    std::fs::write(repo.join("a.txt"), "a\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "one"]);
    let starts = dir.path().join("starts");
    let claude = dir.path().join("claude");
    std::fs::write(
        &claude,
        format!(
            "#!/bin/sh\nif [ \"$1\" = plugin ] && [ \"$2\" = test ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\nif [ \"$1\" = -p ] && [ \"$2\" = /usage ]; then echo '{{\"type\":\"result\",\"is_error\":false,\"result\":\"Current week (all models): 10% used\"}}'; exit 0; fi\necho started >> '{}'\necho hello\nsleep 30\n",
            starts.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = dir.path().join("perf.json");
    // The release Daemon runs `herdr-core` from `PATH`; the test-support core stands in for it.
    let core = dir.path().join("core");
    std::fs::create_dir(&core).unwrap();
    std::os::unix::fs::symlink(built("herdr-core-test"), core.join("herdr-core")).unwrap();
    let path = std::env::join_paths(
        std::iter::once(core).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();

    let ran = Command::new(env!("CARGO_BIN_EXE_perf"))
        .env("PATH", path)
        .args(["--spawn-only", "--rupd"])
        .arg(built("rupd"))
        .arg("--rup")
        .arg(built("rup"))
        .arg("--claude")
        .arg(&claude)
        .arg("--spawn-project")
        .arg(&repo)
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap();

    let printed = String::from_utf8_lossy(&ran.stdout);
    assert_eq!(
        ran.status.code(),
        Some(0),
        "{printed}{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    let started = std::fs::read_to_string(&starts).unwrap();
    assert_eq!(
        started.lines().count(),
        20,
        "ten Agents in each of two modes"
    );
    for mode in ["worktrees on", "worktrees off"] {
        assert!(printed.contains(&format!("spawn {mode}")), "{printed}");
    }
}

#[test]
fn g2g_the_table_splits_roundups_part_from_claude_codes() {
    let mut run = Run::new();
    run.insert(
        "worktrees off".into(),
        vec![sample(&[("plan", 1.0), ("exec", 4.0)], 900.0)],
    );
    run.insert(
        "worktrees on".into(),
        vec![sample(
            &[
                ("plan", 10.0),
                ("take", 20.0),
                ("branch", 5.0),
                ("exec", 5.0),
            ],
            800.0,
        )],
    );

    let rows = perf::spawn::table(&run).join("\n");

    for stage in ["plan", "take", "branch", "exec", "roundup", "claude start"] {
        assert!(rows.contains(stage), "{stage}: {rows}");
    }
    let on = rows
        .lines()
        .find(|l| l.contains("worktrees on") && l.contains("roundup"))
        .unwrap();
    assert!(on.contains("40.0"), "{on}");
    let claude = rows
        .lines()
        .find(|l| l.contains("worktrees on") && l.contains("claude start"))
        .unwrap();
    assert!(claude.contains("800.0"), "{claude}");

    let out = tempfile::tempdir().unwrap().keep().join("perf.json");
    perf::spawn::record(&out, &run).unwrap();
    let written: serde_json::Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    assert_eq!(written["spawn"]["worktrees on"]["roundup"]["p95"], 40.0);
    assert_eq!(written["spawn"]["worktrees on"]["claude"]["p95"], 800.0);
}

#[test]
fn g2g_roundups_part_p95_over_300_ms_fails_and_claude_codes_never_does() {
    let slow_claude = |mode: &str| {
        let mut run = Run::new();
        run.insert(
            mode.into(),
            vec![sample(&[("plan", 5.0), ("exec", 5.0)], 60_000.0)],
        );
        run
    };
    assert!(perf::spawn::over_budget(&slow_claude("worktrees on")).is_empty());

    let mut run = slow_claude("worktrees on");
    run.insert(
        "worktrees off".into(),
        (0..10)
            .map(|n| sample(&[("plan", if n == 9 { 301.0 } else { 5.0 })], 1.0))
            .collect(),
    );
    let over = perf::spawn::over_budget(&run);
    assert_eq!(over.len(), 1);
    assert_eq!(over[0].0, "worktrees off");
}

#[test]
fn g2g_no_claude_skips_the_spawn_rows() {
    let empty = tempfile::tempdir().unwrap();
    let ran = Command::new(env!("CARGO_BIN_EXE_perf"))
        .arg("--spawn-only")
        .env("PATH", empty.path())
        .output()
        .unwrap();

    assert_eq!(ran.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&ran.stdout).contains("spawn: skipped, no claude"));
}
