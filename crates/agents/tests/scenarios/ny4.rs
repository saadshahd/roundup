use contracts::Kind;
use serde_json::json;

use crate::common::{Fixture, GATED, status_of, until_file};

#[tokio::test]
async fn ny4_every_needs_you_path_carries_a_readable_question() {
    let rows = [
        json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash", "tool_input": {"command": "ls"}}),
        json!({"hook_event_name": "PermissionRequest", "tool_name": "AskUserQuestion",
               "tool_input": {"questions": [{"question": ""}]}}),
        json!({"hook_event_name": "PermissionRequest", "tool_name": "{}"}),
        json!({"hook_event_name": "Elicitation", "message": "", "mcp_server_name": ""}),
        json!({"hook_event_name": "Elicitation", "message": "Pick a color?"}),
        json!({"hook_event_name": "Stop", "last_assistant_message": "Should I ship it?"}),
        json!({"hook_event_name": "Stop", "last_assistant_message": "Should I ship it?\n\n```card\n{\"questions\":[\"{}\"]}\n```"}),
        json!({"hook_event_name": "Stop",
               "last_assistant_message": "Waiting for the check run to finish so its log can be read."}),
    ];
    for payload in rows {
        let f = Fixture::running(GATED);
        let node = f.spawn(None, None).await.unwrap();
        until_file(&f.dir.path().join("ready")).await;
        let attempt = f.attempt(&node.base.id).await;
        f.call(
            "agent.signal",
            json!({"id": node.base.id, "attempt": attempt, "payload": payload}),
        )
        .await
        .unwrap();
        let tree = f.tree().await;
        let status = status_of(&tree, &node.base.id);
        if status.kind == Kind::NeedsYou {
            let question = status.label.strip_prefix("asks: ").unwrap_or(&status.label);
            assert!(
                question.chars().any(char::is_alphabetic) && !question.starts_with(['{', '[']),
                "{payload}: {}",
                status.label
            );
        }
        if payload["tool_name"] == "{}" {
            assert_ne!(status.label, "{}", "{payload}");
        }
    }
}
