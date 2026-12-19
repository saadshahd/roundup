use super::*;
use std::os::unix::fs::PermissionsExt;

fn fake_claude(dir: &std::path::Path, answer: &str) -> String {
    let script = dir.join("claude");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\ncat >/dev/null\necho run >> '{}'\nsleep 0.3\n{answer}\n",
            dir.join("runs").display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script.display().to_string()
}

fn runs(dir: &std::path::Path) -> usize {
    std::fs::read_to_string(dir.join("runs")).map_or(0, |runs| runs.lines().count())
}

async fn guess(h: &Harness) -> Value {
    h.asks.call(&h.ctx, "ask.guess", Value::Null).await.unwrap()
}

#[tokio::test]
async fn a8048_one_guess_call_per_open() {
    let dir = tempfile::tempdir().unwrap();
    let claude = fake_claude(
        dir.path(),
        r#"echo '{"structured_output":{"text":"Review PR 8026"}}'"#,
    );
    let h = Harness::open_with(dir.path(), &claude);
    assert_eq!(guess(&h).await, json!({"text": "Review PR 8026"}));
    assert_eq!(runs(dir.path()), 1);
    assert_eq!(guess(&h).await, json!({"text": "Review PR 8026"}));
    assert_eq!(runs(dir.path()), 2);
}

#[tokio::test]
async fn a8048_a_second_request_shares_the_call_in_flight() {
    let dir = tempfile::tempdir().unwrap();
    let claude = fake_claude(
        dir.path(),
        r#"echo '{"structured_output":{"text":"Review PR 8026"}}'"#,
    );
    let h = Harness::open_with(dir.path(), &claude);
    let (first, second) = tokio::join!(guess(&h), guess(&h));
    assert_eq!(first, second);
    assert_eq!(first["text"], "Review PR 8026");
    assert_eq!(runs(dir.path()), 1);
}

#[tokio::test]
async fn a8048_a_failed_call_returns_no_text() {
    let dir = tempfile::tempdir().unwrap();
    let claude = fake_claude(dir.path(), "echo not json; exit 1");
    let h = Harness::open_with(dir.path(), &claude);
    assert_eq!(guess(&h).await, json!({"text": null}));
    assert_eq!(h.list().await, json!([]));
}

#[tokio::test]
async fn a8048_a_guess_reads_only_the_recent_asks() {
    let dir = tempfile::tempdir().unwrap();
    let claude = fake_claude(
        dir.path(),
        r#"echo '{"structured_output":{"text":"Review PR 8026"}}'"#,
    );
    let h = Harness::open_with(dir.path(), &claude);
    h.list().await;
    corrupt_oldest(dir.path());
    assert_eq!(guess(&h).await, json!({"text": "Review PR 8026"}));
}
