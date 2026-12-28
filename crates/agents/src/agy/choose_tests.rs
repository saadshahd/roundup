#![allow(clippy::unwrap_used)]
use super::choose::run;
use super::models;
use serde_json::Value;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

fn stand_in(dir: &std::path::Path, check_hook: bool) -> std::path::PathBuf {
    let bin = dir.join("agy");
    let guard = if check_hook {
        "[ -f .agents/hooks.json ] || { echo 'no hook' >&2; exit 1; }\ncp .agents/hooks.json $D/hooks.json"
    } else {
        ""
    };
    let body = format!(
        "#!/bin/sh\nD={d}\nprintf '%s\\n' \"$@\" > $D/args\n{guard}\ncat > $D/stdin\nprintf '{{\"result\":\"{{\\\\\"answers\\\\\":[{{\\\\\"item\\\\\":1,\\\\\"choice\\\\\":\\\\\"a\\\\\"}}]}}\"}}'\n",
        d = dir.display()
    );
    std::fs::write(&bin, body).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

fn listed() {
    models::TEST_READ.with(|read| {
        *read.borrow_mut() = Some(vec![("gemini-4-hydrogen-low".into(), "Hydrogen".into())]);
    });
}

#[tokio::test]
async fn hu201_agy_runs_with_a_denying_hook() {
    listed();
    let dir = tempfile::tempdir().unwrap();
    let bin = stand_in(dir.path(), true);
    let answer: Value = run(bin.as_os_str(), "sys", "{}", "in", Duration::from_secs(10))
        .await
        .unwrap();
    assert_eq!(answer["answers"][0]["choice"], "a");
    let hooks: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("hooks.json")).unwrap())
            .unwrap();
    let entry = &hooks["roundup"]["PreToolUse"][0];
    assert_eq!(entry["matcher"], "*");
    assert!(
        entry["hooks"][0]["command"]
            .as_str()
            .unwrap()
            .contains(r#"{"decision":"deny"}"#)
    );
    let args = std::fs::read_to_string(dir.path().join("args")).unwrap();
    let args: Vec<&str> = args.lines().collect();
    for flag in [
        "--print",
        "--sandbox",
        "--disable-slash-commands",
        "--json-schema",
    ] {
        assert!(args.contains(&flag), "{flag}");
    }
    assert!(
        args.windows(2)
            .any(|pair| pair == ["--output-format", "json"])
    );
    assert!(
        args.windows(2)
            .any(|pair| pair == ["--model", "gemini-4-hydrogen-low"])
    );
    assert!(
        !args
            .iter()
            .any(|arg| arg.contains("approve") || arg.contains("yolo"))
    );
}

#[tokio::test]
async fn hu201_agy_makes_no_call_without_its_small_model() {
    models::TEST_READ.with(|read| *read.borrow_mut() = Some(Vec::new()));
    let dir = tempfile::tempdir().unwrap();
    let bin = stand_in(dir.path(), true);
    let called = run::<Value>(bin.as_os_str(), "sys", "{}", "in", Duration::from_secs(10)).await;
    assert!(called.is_err());
    assert!(!dir.path().join("args").exists());
}
