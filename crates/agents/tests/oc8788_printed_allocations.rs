#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use std::{alloc::System, io::Write, path::Path, sync::Mutex};

use agents::claude_code::Launcher;
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn launcher(dir: &Path) -> Launcher {
    Launcher::new("unused", dir.join("claude.json"), dir.join("rup"), None)
}

fn record(kind: &str, text: &str) -> String {
    let entry =
        serde_json::json!({"type": kind, "message": {"content": [{"type": "text", "text": text}]}});
    format!("{entry}\n")
}

fn allocated(work: impl FnOnce()) -> usize {
    let region = Region::new(ALLOCATOR);
    work();
    region.change().bytes_allocated
}

#[test]
fn oc8788d_an_appended_record_allocates_under_1mb() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("record.jsonl");
    let launcher = launcher(dir.path());
    let filler = record("user", &"x".repeat(1 << 20));
    let mut file = std::fs::File::create(&path).unwrap();
    for _ in 0..100 {
        file.write_all(filler.as_bytes()).unwrap();
    }
    file.write_all(record("assistant", "```sh\ncargo build\n```").as_bytes())
        .unwrap();
    assert_eq!(
        launcher.printed_commands_at(&path).unwrap(),
        ["cargo build"]
    );

    file.write_all(record("assistant", "```sh\ncargo test\n```").as_bytes())
        .unwrap();
    file.flush().unwrap();
    let mut found = Vec::new();
    let bytes = allocated(|| found = launcher.printed_commands_at(&path).unwrap());
    assert_eq!(found, ["cargo build", "cargo test"]);
    assert!(
        bytes < 1 << 20,
        "one appended record allocated {bytes} bytes"
    );
}

#[test]
fn oc8788d_a_replaced_transcript_is_read_whole_once() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("record.jsonl");
    let launcher = launcher(dir.path());
    let filler = record("user", &"x".repeat(1 << 20));
    std::fs::write(
        &path,
        format!("{filler}{}", record("assistant", "```sh\nold\n```")),
    )
    .unwrap();
    assert_eq!(launcher.printed_commands_at(&path).unwrap(), ["old"]);

    let replacement = dir.path().join("replacement.jsonl");
    std::fs::write(
        &replacement,
        format!("{filler}{filler}{}", record("assistant", "```sh\nnew\n```")),
    )
    .unwrap();
    std::fs::rename(&replacement, &path).unwrap();
    let mut found = Vec::new();
    let whole = allocated(|| found = launcher.printed_commands_at(&path).unwrap());
    assert_eq!(found, ["new"]);
    assert!(
        whole > 2 << 20,
        "the replacement was read whole: {whole} bytes"
    );

    let again = allocated(|| found = launcher.printed_commands_at(&path).unwrap());
    assert_eq!(found, ["new"]);
    assert!(again < 1 << 20, "the second read allocated {again} bytes");
}
