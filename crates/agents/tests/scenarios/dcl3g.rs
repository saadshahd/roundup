use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use contracts::Kind;
use serde_json::json;

use crate::common::{Fixture, fake_claude, status_of};

fn ps_rows() -> Vec<(u32, u32, String)> {
    let out = Command::new("ps")
        .args(["-ax", "-ww", "-o", "pid=,ppid=,args="])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let pid = words.next()?.parse().ok()?;
            let parent = words.next()?.parse().ok()?;
            Some((pid, parent, words.collect::<Vec<_>>().join(" ")))
        })
        .collect()
}

fn descends(rows: &[(u32, u32, String)], mut pid: u32, root: u32) -> bool {
    while let Some((_, parent, _)) = rows.iter().find(|row| row.0 == pid) {
        if *parent == root {
            return true;
        }
        pid = *parent;
    }
    false
}

#[tokio::test]
async fn dcl3g_live_process_lookup_holds_a_versioned_binary_working() {
    let dir = tempfile::tempdir().unwrap();
    let snapshots = dir.path().join("shell-snapshots");
    std::fs::create_dir(&snapshots).unwrap();
    let snapshot = snapshots.join("snapshot-bash-1.sh");
    std::fs::write(&snapshot, "").unwrap();
    let staged = fake_claude(
        dir.path(),
        &format!(
            "/bin/bash -c \"source {} && eval 'sleep 30'\" < /dev/null\nsleep 120",
            snapshot.display()
        ),
    );
    let versions = dir.path().join("versions");
    std::fs::create_dir(&versions).unwrap();
    let bin = versions.join("2.1.323");
    std::fs::rename(&staged, &bin).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let f = Fixture::over(dir, rpc::Bus::new(), &bin.to_string_lossy());

    let node = f.spawn(None, None).await.unwrap();
    let id = node.base.id;
    let attempt = f.attempt(&id).await;
    let signal = |event: &'static str| {
        f.call(
            "agent.signal",
            json!({"id": id, "attempt": attempt, "payload": {"hook_event_name": event}}),
        )
    };
    signal("UserPromptSubmit").await.unwrap();

    let terminal = f
        .tree()
        .await
        .iter()
        .find(|n| n.id == id)
        .unwrap()
        .terminal_id();
    let root = f
        .terminals
        .program_pid(&terminal.expect("a Terminal"))
        .expect("(a) the program has a pid while it lives");
    let found = std::cell::Cell::new(None);
    f.until(|_| {
        let rows = ps_rows();
        let row = rows
            .iter()
            .find(|row| row.2.contains("shell-snapshots/") && row.2.contains("eval 'sleep 30'"));
        if let Some(row) = row {
            assert!(
                descends(&rows, row.0, root),
                "(a) the shell is under {root}"
            );
            found.set(Some(row.0));
        }
        row.is_some()
    })
    .await;
    let shell = found.get().expect("(a) a tool shell shows in ps");

    signal("Stop").await.unwrap();
    let tree = f
        .until(|tree| {
            let status = status_of(tree, &id);
            status.kind == Kind::Working && status.label.contains("waiting on `sleep 30`")
        })
        .await;
    assert_eq!(status_of(&tree, &id).kind, Kind::Working);

    let rows = ps_rows();
    for (pid, parent, args) in &rows {
        if *parent == shell && args.starts_with("sleep") {
            Command::new("kill").arg(pid.to_string()).status().unwrap();
        }
    }
    Command::new("kill")
        .arg(shell.to_string())
        .status()
        .unwrap();
    let tree = f
        .until(|tree| status_of(tree, &id).kind == Kind::Idle)
        .await;
    assert_eq!(status_of(&tree, &id).kind, Kind::Idle);
}
