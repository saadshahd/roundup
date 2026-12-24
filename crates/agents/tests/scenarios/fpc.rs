use std::time::Duration;

use crate::common::{Fixture, GATED, until_file};
use crate::steer::{frozen, signal};

fn with_context(lines: usize) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let bin = crate::common::fake_claude(dir.path(), GATED);
    let wiring = agents::Quiet::default().with_context(move || {
        let jobs: Vec<String> = (1..=lines)
            .map(|n| format!("Todo {n}: open Job {}", "w".repeat(100)))
            .collect();
        format!("Your Rail name is x.\n{}", jobs.join("\n"))
    });
    let bus = rpc::Bus::new();
    let events = bus.subscribe();
    let (agents, terminals) = crate::common::open_wired(
        dir.path(),
        &bus,
        &bin,
        agents::worktree::Git::from_env(),
        wiring,
    );
    frozen(
        Fixture {
            dir,
            bus,
            events,
            agents,
            terminals,
        },
        Duration::from_secs(30),
    )
}

#[tokio::test]
async fn fpc1_a_long_context_is_cut_beside_the_whole_prompt() {
    let f = with_context(60);
    let prompt = "p".repeat(4096);
    let node = f.spawn(None, Some(&prompt)).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    signal(&f, &node.id, "SessionStart").await;

    let body = &f.until_inbox(1).await[0].1;
    assert!(body.starts_with(&prompt), "the prompt is whole");
    assert!(body.len() <= 8192, "{}", body.len());
    let context = body.split("<roundup-context>\n").nth(1).unwrap();
    let last = context
        .trim_end_matches("\n</roundup-context>")
        .lines()
        .last()
        .unwrap();
    assert!(
        last.starts_with("and ") && last.ends_with(" more open Jobs"),
        "{last}"
    );
    let kept = context.matches("\nTodo ").count();
    assert_eq!(last, format!("and {} more open Jobs", 60 - kept));
}

#[tokio::test]
async fn fpc1_a_context_that_fits_is_delivered_whole() {
    let f = with_context(3);
    let node = f.spawn(None, Some("short")).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    signal(&f, &node.id, "SessionStart").await;

    let body = &f.until_inbox(1).await[0].1;
    assert!(body.contains("Todo 3: open Job"), "{body}");
    assert!(!body.contains("more open Jobs"), "{body}");
}

#[tokio::test]
async fn fpc2_a_prompt_over_8192_bytes_is_refused_before_the_row_starts() {
    let f = Fixture::new();
    let err = f.spawn(None, Some(&"p".repeat(9000))).await.unwrap_err();
    assert_eq!(err.code, -32602);
    assert!(err.message.contains("body must be 1 to 8192 bytes"));
    assert!(f.tree().await.is_empty());
}

#[tokio::test]
async fn fpc5_an_accepted_order_text_is_delivered_not_refused_for_size() {
    let f = with_context(60);
    let parent = f.workstream("team", None).await;
    let params = serde_json::json!({
        "prompt": "é".repeat(3400),
        "order": {"kind": "work", "ask": "port the parser", "done": "the parser tests pass", "limits": ["touch no CI file", "do not push"]},
        "pin": {"facts": ["a"], "draft": null},
    });
    let node = crate::orders::spawn_by(&f, &parent, params).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    signal(&f, &node.base.id, "SessionStart").await;

    let body = &f.until_inbox(1).await[0].1;
    assert!(body.len() <= 8192, "{}", body.len());
    assert!(body.contains("<roundup-context>"), "{body}");
    assert!(body.contains("message_report"), "{body}");
}
