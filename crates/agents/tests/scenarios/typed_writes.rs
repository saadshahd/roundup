use std::path::Path;
use std::time::Duration;

use crate::steer::*;

#[tokio::test]
async fn h16_no_signal_text_reaches_the_terminal_and_only_one_function_writes_to_it() {
    let (f, id) = idle(BOUND).await;
    for event in ["UserPromptSubmit", "PermissionRequest", "Stop"] {
        signal(&f, &id, event).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(read(&typed(&f)), "", "a Signal became input");

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut callers = vec![];
    let mut enters = vec![];
    for dir in ["agents/src", "rupd/src"] {
        collect(&root.join(dir), &WRITES, &mut callers);
    }
    for dir in ["agents/src", "messages/src", "rupd/src"] {
        collect(&root.join(dir), &ENTERS, &mut enters);
    }
    assert_eq!(
        callers,
        [
            "agents/src/ending.rs: 1",
            "agents/src/printed_run.rs: 1",
            "agents/src/reach.rs: 2",
            "agents/src/steer.rs: 5",
            "src/phone/wire.rs: 1"
        ]
    );
    assert_eq!(
        enters,
        [
            "messages/src/note_inbox.rs: 1",
            "messages/src/submitted.rs: 1"
        ],
        "another caller of the lone Enter"
    );
}

const WRITES: [&str; 4] = [
    "terminals.write(",
    ".write_with(",
    ".write_user(",
    ".write_when_clear(",
];

const ENTERS: [&str; 3] = ["inbox.enter(", "agents.enter(", "Agents::enter("];

fn collect(dir: &Path, calls: &[&str], found: &mut Vec<String>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().collect();
    entries.sort_by_key(std::fs::DirEntry::path);
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "tests") {
                collect(&path, calls, found);
            }
            continue;
        }
        if path.to_string_lossy().ends_with("_tests.rs") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let code = text.split("#[cfg(test)]").next().unwrap_or_default();
        let squeezed: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        let count = calls
            .iter()
            .map(|call| squeezed.matches(call).count())
            .sum::<usize>();
        if count > 0 {
            let name = path.strip_prefix(dir.parent().unwrap().parent().unwrap());
            found.push(format!("{}: {count}", name.unwrap().display()));
        }
    }
}

async fn h20_one_write(text: &str) {
    let (f, id) = idle(Duration::from_secs(30)).await;
    let call = steer(&f, &id, text);
    let sent = paste(text);
    assert_eq!(until_typed(&f, sent.len()).await, sent);
    let write = &sent[..];
    assert!(write.starts_with("Follow this instruction: \x1b[200~"));
    assert_eq!(write.matches("\x1b[200~").count(), 1);
    assert_eq!(write.matches('\r').count(), 1);
    signal(&f, &id, "UserPromptSubmit").await;
    call.await.unwrap().unwrap();
}

#[tokio::test]
async fn h20_four_line_steer_has_typed_lead_in() {
    h20_one_write("fix\n\nLimits:\n- edit no file").await;
}

#[tokio::test]
async fn h20_one_line_steer_has_typed_lead_in() {
    h20_one_write("run the tests").await;
}
