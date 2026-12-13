#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use contracts::terminal::SpawnParams;
use rpc::Bus;
use terminal::{Output, Terminals};

fn threads() -> Vec<String> {
    fs::read_dir("/proc/self/task")
        .unwrap()
        .map(|task| fs::read_to_string(task.unwrap().path().join("comm")).unwrap_or_default())
        .collect()
}

fn cat(cwd: &Path) -> SpawnParams {
    SpawnParams {
        cwd: cwd.to_string_lossy().into_owned(),
        command: Some(vec!["/bin/cat".into()]),
        env: BTreeMap::new(),
        unset: Vec::new(),
        cols: 80,
        rows: 24,
        machine: None,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tt9051a_forty_terminals_start_no_thread_each() {
    let dir = tempfile::tempdir().unwrap();
    let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
    let mut spawned = Vec::new();
    let mut counts = Vec::new();
    for upto in [1, 10, 40] {
        while spawned.len() < upto {
            let mut one = terminals.spawn(cat(dir.path())).await.unwrap();
            terminals.write(&one.id, b"hi\n").await.unwrap();
            while let Some(output) = one.output.next().await {
                if matches!(output, Output::Bytes { ref bytes, .. } if bytes.windows(2).any(|w| w == b"hi"))
                {
                    break;
                }
            }
            spawned.push(one);
        }
        let names = threads();
        assert!(
            names.iter().all(|name| !name.starts_with("terminal-")),
            "a Terminal thread exists: {names:?}"
        );
        counts.push(names.len());
    }
    let (low, high) = (counts.iter().min().unwrap(), counts.iter().max().unwrap());
    assert!(
        high - low <= 2,
        "thread counts at 1, 10 and 40 Terminals: {counts:?}"
    );
    for one in &spawned {
        terminals.kill(&one.id).await.unwrap();
    }
}

#[test]
fn tt9051a_no_terminal_thread_builder_in_source() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut dirs = vec![src];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let text = fs::read_to_string(&path).unwrap();
                assert!(
                    !(text.contains("thread::Builder") && text.contains("\"terminal-")),
                    "{} starts a thread named for a Terminal",
                    path.display()
                );
            }
        }
    }
}
