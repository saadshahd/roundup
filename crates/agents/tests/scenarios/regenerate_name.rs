use contracts::agent::RailNode;
use serde_json::json;

use crate::common::Fixture;
use crate::steer::read;

const REGENERATE_SESSION: &str = "22222222-2222-2222-2222-222222222222";

fn regenerating(answer: &str) -> String {
    format!(
        "case \"$*\" in *--json-schema*) cat > \"$0.input\"; echo '{answer}';; *) sleep 30;; esac"
    )
}

impl Fixture {
    async fn submit_prompt(&self, id: &str, prompt: &str) {
        let payload = json!({"hook_event_name": "UserPromptSubmit", "prompt": prompt});
        self.call(
            "agent.signal",
            json!({"id": id, "attempt": self.attempt(id).await, "payload": payload}),
        )
        .await
        .unwrap();
    }

    async fn named(&self, id: &str) -> String {
        let tree: Vec<RailNode> = self.tree().await;
        tree.into_iter()
            .find(|n| n.base.id == id)
            .unwrap()
            .base
            .name
    }

    async fn with_conversation(&self, prompts: &[&str]) -> RailNode {
        let node = self.spawn(None, Some("start")).await.unwrap();
        let payload = json!({"hook_event_name": "SessionStart", "session_id": REGENERATE_SESSION, "source": "startup"});
        self.call(
            "agent.signal",
            json!({"id": node.id, "attempt": self.attempt(&node.id).await, "payload": payload}),
        )
        .await
        .unwrap();
        let records: String = prompts
            .iter()
            .map(|p| format!("{}\n", json!({"type": "user", "message": {"content": p}})))
            .collect();
        let name = format!("{REGENERATE_SESSION}.jsonl");
        let mut stack = vec![self.dir.path().to_owned()];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                if entry.path().is_dir() {
                    stack.push(entry.path());
                } else if entry.file_name().to_string_lossy() == name {
                    std::fs::write(entry.path(), &records).unwrap();
                }
            }
        }
        node
    }

    async fn regenerate(&self, id: &str) -> Result<serde_json::Value, rpc::RpcError> {
        self.call("rail.regenerateName", json!({"id": id})).await
    }
}

#[tokio::test]
async fn rgn2_the_stored_name_is_the_users() {
    let f = Fixture::running(&regenerating(
        r#"{"structured_output":{"name":"Fix Refresh Race"}}"#,
    ));
    let node = f
        .with_conversation(&["first prompt", "newest prompt"])
        .await;

    let named = f.regenerate(&node.id).await.unwrap();

    assert_eq!(named["name"], "Fix Refresh Race");
    f.submit_prompt(&node.id, "something else entirely").await;
    assert_eq!(f.named(&node.id).await, "Fix Refresh Race");
}

#[tokio::test]
async fn rgn4_the_stored_name_keeps_the_limit_and_the_suffix() {
    let long = "x".repeat(60);
    let f = Fixture::running(&regenerating(&format!(
        r#"{{"structured_output":{{"name":"{long}"}}}}"#
    )));
    let node = f.with_conversation(&["a prompt"]).await;
    assert!(f.regenerate(&node.id).await.is_err());

    let f = Fixture::running(&regenerating(r#"{"structured_output":{"name":"Taken"}}"#));
    let first = f.with_conversation(&["a prompt"]).await;
    f.regenerate(&first.id).await.unwrap();
    let second = f.spawn(None, Some("other")).await.unwrap();
    let payload = json!({"hook_event_name": "SessionStart", "session_id": REGENERATE_SESSION, "source": "startup"});
    f.call(
        "agent.signal",
        json!({"id": second.id, "attempt": f.attempt(&second.id).await, "payload": payload}),
    )
    .await
    .unwrap();
    let again = f.regenerate(&second.id).await.unwrap();
    assert_eq!(again["name"], "Taken 2");

    let max = "y".repeat(42);
    let f = Fixture::running(&regenerating(&format!(
        r#"{{"structured_output":{{"name":"{max}"}}}}"#
    )));
    let node = f.with_conversation(&["a prompt"]).await;
    f.regenerate(&node.id).await.unwrap();
    assert!(f.named(&node.id).await.chars().count() <= 42);
}

#[tokio::test]
async fn rgn3_an_empty_or_refused_answer_is_a_failure() {
    let f = Fixture::running(&regenerating(r#"{"structured_output":{"name":"  "}}"#));
    let node = f.with_conversation(&["a prompt"]).await;
    let before = f.named(&node.id).await;

    assert!(f.regenerate(&node.id).await.is_err());
    assert_eq!(f.named(&node.id).await, before);
}

#[tokio::test]
async fn rgn3_no_conversation_or_a_mode_is_invalid_params() {
    let f = Fixture::running(&regenerating(r#"{"structured_output":{"name":"A"}}"#));
    let node = f.spawn(None, Some("start")).await.unwrap();

    let error = f.regenerate(&node.id).await.unwrap_err();

    assert_eq!(error.code, rpc::code::INVALID_PARAMS);

    let mode = f
        .call(
            "agent.createMode",
            json!({"name": "team", "prompt": "Review it"}),
        )
        .await
        .unwrap();
    let error = f
        .regenerate(mode["id"].as_str().unwrap())
        .await
        .unwrap_err();
    assert_eq!(error.code, rpc::code::INVALID_PARAMS);
}

fn input_of(f: &Fixture) -> String {
    read(&f.dir.path().join("fake-claude.input"))
}

#[tokio::test]
async fn rgn4_the_call_carries_the_guide_and_the_newest_prompts_within_the_bound() {
    let bin = regenerating(r#"{"structured_output":{"name":"Fine"}}"#);
    let f = Fixture::running_wired(&bin, agents::Quiet::default().with_guide("Use verbs"));
    let prompts: Vec<String> = (0..12).map(|n| format!("prompt-{n:02}")).collect();
    let refs: Vec<&str> = prompts.iter().map(String::as_str).collect();
    let node = f.with_conversation(&refs).await;
    f.regenerate(&node.id).await.unwrap();

    let input = input_of(&f);
    assert!(input.contains("Use verbs"), "{input}");
    let newest = input.find("prompt-11").unwrap();
    let older = input.find("prompt-10").unwrap();
    assert!(newest < older);
    assert!(input.contains("prompt-04"));
    assert!(!input.contains("prompt-03"), "{input}");

    let big = "é".repeat(5000);
    let long: Vec<String> = (0..8).map(|n| format!("{n}{big}")).collect();
    let refs: Vec<&str> = long.iter().map(String::as_str).collect();
    let f = Fixture::running_wired(&bin, agents::Quiet::default().with_guide("Use verbs"));
    let node = f.with_conversation(&refs).await;
    f.regenerate(&node.id).await.unwrap();
    let input = input_of(&f);
    assert!(input.len() <= 6 * 1024 + 1024, "{}", input.len());
    assert!(input.contains("7é"));
    assert!(!input.contains("0é"));
}

#[tokio::test]
async fn rgn4_the_agent_gets_no_turn_and_no_terminal_write() {
    let script = "case \"$*\" in *--json-schema*) cat > \"$0.input\"; echo '{\"structured_output\":{\"name\":\"Quiet Name\"}}';; *) cat > \"$0.typed\";; esac";
    let f = Fixture::running(script);
    let node = f.with_conversation(&["a prompt"]).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let before = f.inbox();
    f.regenerate(&node.id).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;

    assert_eq!(read(&f.dir.path().join("fake-claude.typed")), "");
    assert_eq!(f.inbox(), before);
}

#[tokio::test]
async fn rgn3_the_time_limit_is_a_failure() {
    let f = Fixture::running("sleep 60");
    let node = f.with_conversation(&["a prompt"]).await;
    let before = f.named(&node.id).await;
    tokio::time::pause();

    let error = f.regenerate(&node.id).await.unwrap_err();

    assert_eq!(error.code, rpc::code::INTERNAL);
    assert_eq!(f.named(&node.id).await, before);
}
