use std::process::Command;

use contracts::Kind;
use serde_json::json;

use crate::common::{Fixture, fake_claude, status_of};

#[tokio::test]
async fn ts8_a_stop_reads_the_process_table_with_no_title_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let snapshots = dir.path().join("shell-snapshots");
    std::fs::create_dir(&snapshots).unwrap();
    let snapshot = snapshots.join("snapshot-bash-1.sh");
    std::fs::write(&snapshot, "").unwrap();
    let marker = "ts8-tool-shell";
    let staged = fake_claude(
        dir.path(),
        &format!(
            "/bin/bash -c \"source {} && eval 'sleep 25 # {marker}'\" < /dev/null &\nsleep 120",
            snapshot.display()
        ),
    );
    let f = Fixture::over(dir, rpc::Bus::new(), &staged);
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
    let shell = std::cell::Cell::new(None);
    f.until(|_| {
        let out = Command::new("pgrep").args(["-f", marker]).output().unwrap();
        let pid = String::from_utf8_lossy(&out.stdout)
            .lines()
            .find_map(|line| line.trim().parse::<u32>().ok());
        shell.set(pid);
        pid.is_some()
    })
    .await;

    signal("Stop").await.unwrap();
    let tree = f
        .until(|tree| {
            let status = status_of(tree, &id);
            status.kind == Kind::Working && status.label.contains(marker)
        })
        .await;
    assert_eq!(status_of(&tree, &id).kind, Kind::Working);

    Command::new("pkill").args(["-f", marker]).status().unwrap();
    let tree = f
        .until(|tree| status_of(tree, &id).kind == Kind::Idle)
        .await;
    assert_eq!(status_of(&tree, &id).kind, Kind::Idle);
}
