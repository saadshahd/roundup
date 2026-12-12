//! A9 a first prompt names its Agent.

use contracts::agent::RailNode;
use rpc::Module;
use serde_json::json;

use crate::common::{Fixture, hold_starts, release};

impl Fixture {
    async fn submit(&self, id: &str, prompt: &str) {
        let payload = json!({"hook_event_name": "UserPromptSubmit", "prompt": prompt});
        self.call(
            "agent.signal",
            json!({"id": id, "attempt": self.attempt(id).await, "payload": payload}),
        )
        .await
        .unwrap();
    }

    async fn name_of(&self, id: &str) -> String {
        let tree: Vec<RailNode> = self.tree().await;
        tree.into_iter()
            .find(|n| n.base.id == id)
            .unwrap()
            .base
            .name
    }
}

#[tokio::test]
async fn a4452b_first_user_message_is_the_users_words() {
    let mut f = Fixture::running("sleep 30");
    let node = f
        .spawn(None, Some("roundup coordination must not name this agent"))
        .await
        .unwrap();
    assert_eq!(node.name, "New Agent");
    f.changed();

    f.submit(&node.id, "Fix the refresh race in token.ts").await;

    assert_eq!(f.name_of(&node.id).await, "Fix Refresh Race");
    assert_eq!(f.changed(), 1);
}

const AGY_PRE_INVOCATION: &str = include_str!("../../src/agy/recorded/pre_invocation.json");

impl Fixture {
    async fn agy_prompt(&self, id: &str, input: &str) {
        let mut payload: serde_json::Value = serde_json::from_str(AGY_PRE_INVOCATION).unwrap();
        payload["lastUserInput"] = json!(input);
        self.call(
            "agent.signal",
            json!({"id": id, "attempt": self.attempt(id).await, "payload": payload}),
        )
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn a9254a_an_agy_agent_is_named_by_its_first_prompt() {
    let mut f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();
    f.changed();

    f.agy_prompt(&node.id, "Fix the refresh race in token.ts")
        .await;
    assert_eq!(f.name_of(&node.id).await, "Fix Refresh Race");
    assert_eq!(f.changed(), 1);

    f.agy_prompt(&node.id, "now write the docs").await;
    assert_eq!(f.name_of(&node.id).await, "Fix Refresh Race");
    assert_eq!(f.changed(), 0);

    let renamed = f.spawn(None, None).await.unwrap();
    f.call("rail.rename", json!({"id": renamed.id, "name": "mine"}))
        .await
        .unwrap();
    f.agy_prompt(&renamed.id, "fix the build").await;
    assert_eq!(f.name_of(&renamed.id).await, "mine");

    let empty = f.spawn(None, None).await.unwrap();
    f.agy_prompt(&empty.id, "").await;
    f.agy_prompt(&empty.id, "fix the build").await;
    assert_eq!(f.name_of(&empty.id).await, "Fix Build");
}

const CODEX_USER_PROMPT_SUBMIT: &str =
    include_str!("../../src/codex/recorded/user_prompt_submit.json");
const CODEX_SESSION_START: &str = include_str!("../../src/codex/recorded/session_start.json");
const OPENCODE_CHAT_MESSAGE: &str = include_str!("../../src/opencode/recorded/chat_message.json");
const OPENCODE_SESSION_CREATED: &str =
    include_str!("../../src/opencode/recorded/session_created.json");
const OPENCODE_SESSION_UPDATED: &str =
    include_str!("../../src/opencode/recorded/session_updated.json");

impl Fixture {
    async fn cut_signal(&self, id: &str, payload: serde_json::Value) {
        self.call(
            "agent.signal",
            json!({
                "id": id,
                "attempt": self.attempt(id).await,
                "payload": agents::cut_payload(&payload),
            }),
        )
        .await
        .unwrap();
    }

    async fn codex_prompt(&self, id: &str, input: &str) {
        let mut payload: serde_json::Value =
            serde_json::from_str(CODEX_USER_PROMPT_SUBMIT).unwrap();
        payload["prompt"] = json!(input);
        self.cut_signal(id, payload).await;
    }

    async fn opencode_prompt(&self, id: &str, text: &str) {
        let mut payload: serde_json::Value = serde_json::from_str(OPENCODE_CHAT_MESSAGE).unwrap();
        payload["output"]["parts"][0]["text"] = json!(text);
        self.cut_signal(id, payload).await;
    }
}

#[tokio::test]
async fn a9254b_a_codex_agent_is_named_by_its_first_prompt() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let enabled = Arc::new(AtomicBool::new(true));
    let switch = Arc::clone(&enabled);
    let mut f = Fixture::running_switched("sleep 30", move || switch.load(Ordering::SeqCst));

    let node = f.spawn(None, None).await.unwrap();
    f.changed();
    let session_start: serde_json::Value = serde_json::from_str(CODEX_SESSION_START).unwrap();
    f.cut_signal(&node.id, session_start).await;
    let mut pre_tool: serde_json::Value = serde_json::from_str(CODEX_USER_PROMPT_SUBMIT).unwrap();
    pre_tool["hook_event_name"] = json!("PreToolUse");
    pre_tool.as_object_mut().unwrap().remove("prompt");
    f.cut_signal(&node.id, pre_tool).await;
    assert_eq!(f.name_of(&node.id).await, "New Agent");
    assert_eq!(f.changed(), 0);

    let recorded: serde_json::Value = serde_json::from_str(CODEX_USER_PROMPT_SUBMIT).unwrap();
    f.cut_signal(&node.id, recorded).await;
    assert_eq!(f.name_of(&node.id).await, "Fix Refresh Race");
    assert_eq!(f.changed(), 1);
    f.codex_prompt(&node.id, "now write the docs").await;
    assert_eq!(f.name_of(&node.id).await, "Fix Refresh Race");
    assert_eq!(f.changed(), 0);

    let given = f.spawn_named(Some("given"), None).await.unwrap();
    f.codex_prompt(&given.id, "fix the build").await;
    assert_eq!(f.name_of(&given.id).await, "given");

    let renamed = f.spawn(None, None).await.unwrap();
    f.call("rail.rename", json!({"id": renamed.id, "name": "mine"}))
        .await
        .unwrap();
    f.codex_prompt(&renamed.id, "fix the build").await;
    assert_eq!(f.name_of(&renamed.id).await, "mine");

    let empty = f.spawn(None, None).await.unwrap();
    f.codex_prompt(&empty.id, "").await;
    f.codex_prompt(&empty.id, "fix the build").await;
    assert_eq!(f.name_of(&empty.id).await, "Fix Build");

    enabled.store(false, Ordering::SeqCst);
    let off = f.spawn(None, None).await.unwrap();
    f.changed();
    f.codex_prompt(&off.id, "fix the build").await;
    assert_eq!(f.name_of(&off.id).await, "New Agent");
    assert_eq!(f.changed(), 0);
    enabled.store(true, Ordering::SeqCst);
    f.codex_prompt(&off.id, "write the docs").await;
    assert_eq!(f.name_of(&off.id).await, "New Agent");
    assert_eq!(f.changed(), 0);
}

#[tokio::test]
async fn a9254c_an_opencode_agent_is_named_by_its_first_prompt() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let enabled = Arc::new(AtomicBool::new(true));
    let switch = Arc::clone(&enabled);
    let mut f = Fixture::running_switched("sleep 30", move || switch.load(Ordering::SeqCst));

    let node = f.spawn(None, None).await.unwrap();
    f.changed();
    for raw in [OPENCODE_SESSION_CREATED, OPENCODE_SESSION_UPDATED] {
        f.cut_signal(&node.id, serde_json::from_str(raw).unwrap())
            .await;
    }
    assert_eq!(f.name_of(&node.id).await, "New Agent");
    assert_eq!(f.changed(), 0);

    let recorded: serde_json::Value = serde_json::from_str(OPENCODE_CHAT_MESSAGE).unwrap();
    f.cut_signal(&node.id, recorded).await;
    assert_eq!(f.name_of(&node.id).await, "Fix Refresh Race");
    assert_eq!(f.changed(), 1);

    f.opencode_prompt(&node.id, "now write the docs").await;
    assert_eq!(f.name_of(&node.id).await, "Fix Refresh Race");
    assert_eq!(f.changed(), 0);

    let given = f.spawn_named(Some("given"), None).await.unwrap();
    f.changed();
    f.opencode_prompt(&given.id, "fix the build").await;
    assert_eq!(f.name_of(&given.id).await, "given");
    assert_eq!(f.changed(), 0);

    let renamed = f.spawn(None, None).await.unwrap();
    f.call("rail.rename", json!({"id": renamed.id, "name": "mine"}))
        .await
        .unwrap();
    f.changed();
    f.opencode_prompt(&renamed.id, "fix the build").await;
    assert_eq!(f.name_of(&renamed.id).await, "mine");
    assert_eq!(f.changed(), 0);

    let empty = f.spawn(None, None).await.unwrap();
    f.opencode_prompt(&empty.id, "").await;
    f.opencode_prompt(&empty.id, "fix the build").await;
    assert_eq!(f.name_of(&empty.id).await, "Fix Build");

    enabled.store(false, Ordering::SeqCst);
    let off = f.spawn(None, None).await.unwrap();
    f.changed();
    f.opencode_prompt(&off.id, "Fix the refresh race in token.ts")
        .await;
    assert_eq!(f.name_of(&off.id).await, "New Agent");
    assert_eq!(f.changed(), 0);
    enabled.store(true, Ordering::SeqCst);
    f.opencode_prompt(&off.id, "now write the docs").await;
    assert_eq!(f.name_of(&off.id).await, "New Agent");
    assert_eq!(f.changed(), 0);
}

#[tokio::test]
async fn a9_later_prompts_never_rename_the_agent() {
    let mut f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();
    f.submit(&node.id, "fix the build").await;
    f.changed();

    f.submit(&node.id, "now write the docs").await;

    assert_eq!(f.name_of(&node.id).await, "Fix Build");
    assert_eq!(f.changed(), 0);
}

#[tokio::test]
async fn a9_a_prompt_with_no_words_left_keeps_the_name_and_still_counts_as_the_first() {
    let mut f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();
    f.changed();

    f.submit(&node.id, "please, the...").await;
    f.submit(&node.id, "fix the build").await;

    assert_eq!(f.name_of(&node.id).await, "New Agent");
    assert_eq!(f.changed(), 0);
}

#[tokio::test]
async fn a9_a_rename_before_the_first_prompt_wins() {
    let f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();
    f.call("rail.rename", json!({"id": node.id, "name": "mine"}))
        .await
        .unwrap();

    f.submit(&node.id, "fix the build").await;

    assert_eq!(f.name_of(&node.id).await, "mine");
}

#[tokio::test]
async fn u6380b_a_door_names_its_workstream() {
    let mut f = Fixture::running("sleep 30");
    let team = f.workstream("New Workstream", None).await;
    f.call("rail.startDoor", json!({"id": team})).await.unwrap();
    f.changed();

    f.submit(&team, "Fix the refresh race in token.ts").await;
    assert_eq!(f.name_of(&team).await, "Fix Refresh Race");
    assert_eq!(f.changed(), 1);

    f.submit(&team, "now write the docs").await;
    assert_eq!(f.name_of(&team).await, "Fix Refresh Race");
    assert_eq!(f.changed(), 0);

    let numbered = f.workstream("Workstream 2", None).await;
    f.call("rail.startDoor", json!({"id": numbered}))
        .await
        .unwrap();
    f.submit(&numbered, "Write the docs").await;
    assert_eq!(f.name_of(&numbered).await, "Write Docs");

    let named = f.workstream("team", None).await;
    f.call("rail.startDoor", json!({"id": named}))
        .await
        .unwrap();
    f.submit(&named, "fix the build").await;
    assert_eq!(f.name_of(&named).await, "team");
}

#[tokio::test]
async fn u6380a_names_are_title_case_within_42() {
    let f = Fixture::running("sleep 30");
    let ok = f.spawn_named(Some(&"a".repeat(42)), None).await.unwrap();
    assert_eq!(ok.name.chars().count(), 42);
    let err = f
        .spawn_named(Some(&"a".repeat(43)), None)
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::INVALID_PARAMS);
    let taken = f.spawn_named(Some(&"a".repeat(42)), None).await.unwrap();
    assert_eq!(taken.name, format!("{} 2", "a".repeat(40)));
    let a = f.spawn(None, None).await.unwrap();
    assert_eq!(a.name, "New Agent");
    let rename = f
        .call("rail.rename", json!({"id": a.id, "name": "b".repeat(43)}))
        .await
        .unwrap_err();
    assert_eq!(rename.code, rpc::code::INVALID_PARAMS);
}

#[tokio::test]
async fn u9532a_a_refused_name_says_its_limit_and_length() {
    let f = Fixture::running("sleep 30");
    let row = f.spawn(None, None).await.unwrap();
    f.call("rail.rename", json!({"id": row.id, "name": "c".repeat(42)}))
        .await
        .unwrap();
    for n in [43, 60] {
        let err = f
            .call("rail.rename", json!({"id": row.id, "name": "d".repeat(n)}))
            .await
            .unwrap_err();
        assert_eq!(err.code, rpc::code::INVALID_PARAMS);
        assert_eq!(
            err.message,
            format!("name is {n} characters; at most 42 are allowed")
        );
        assert_eq!(f.name_of(&row.id).await, "c".repeat(42));
        let spawn = f.spawn_named(Some(&"d".repeat(n)), None).await.unwrap_err();
        assert_eq!(
            spawn.message,
            format!("name is {n} characters; at most 42 are allowed")
        );
    }
}

#[tokio::test]
async fn u6380c_a_user_named_row_keeps_its_name() {
    let mut f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();
    f.call("rail.rename", json!({"id": node.id, "name": "Mine"}))
        .await
        .unwrap();
    f.changed();

    let mut ctx = f.ctx();
    ctx.actor = contracts::Actor {
        kind: contracts::ActorKind::Agent,
        id: node.id.clone(),
        parent: None,
    };
    let err = f
        .agents
        .call(
            &ctx,
            "rail.rename",
            json!({"id": node.id, "name": "Theirs"}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::FORBIDDEN);
    assert_eq!(err.message, "the user named this row; keep its name");
    f.submit(&node.id, "fix the build").await;
    assert_eq!(f.name_of(&node.id).await, "Mine");
    assert_eq!(f.changed(), 0);

    f.call("rail.rename", json!({"id": node.id, "name": "Again"}))
        .await
        .unwrap();
    let f = f.reopen();
    let err = f
        .agents
        .call(&ctx, "rail.rename", json!({"id": node.id, "name": "X"}))
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::FORBIDDEN);
    assert_eq!(f.name_of(&node.id).await, "Again");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a9_a_rename_while_the_agent_is_still_starting_wins_over_the_first_prompt() {
    let f = std::sync::Arc::new(Fixture::running("sleep 30"));
    let config = hold_starts(&f);
    let spawning = {
        let f = std::sync::Arc::clone(&f);
        tokio::spawn(async move { f.spawn(None, None).await })
    };
    let tree = f.until(|t| !t.is_empty()).await;
    let id = tree[0].id.clone();
    f.call("rail.rename", json!({"id": id, "name": "mine"}))
        .await
        .unwrap();
    release(config).await;
    spawning.await.unwrap().unwrap();

    f.submit(&id, "fix the build").await;

    assert_eq!(f.name_of(&id).await, "mine");
}

#[tokio::test]
async fn u176_agents_with_one_prompt_are_numbered_among_their_siblings() {
    let f = Fixture::running("sleep 30");
    let mut names = Vec::new();
    for _ in 0..3 {
        let node = f.spawn(None, None).await.unwrap();
        f.submit(&node.id, "what should this do").await;
        names.push(f.name_of(&node.id).await);
    }
    assert_eq!(
        names,
        [
            "What Should This",
            "What Should This 2",
            "What Should This 3"
        ]
    );
}

impl Fixture {
    async fn spawn_named(
        &self,
        name: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<RailNode, rpc::RpcError> {
        let cwd = self.dir.path().to_string_lossy().into_owned();
        let params = json!({"cwd": cwd, "prompt": prompt, "name": name});
        let node = self.call("agent.spawn", params).await?;
        Ok(serde_json::from_value(node).unwrap())
    }
}

#[tokio::test]
async fn a27_three_same_tag_siblings_are_named_by_their_text() {
    let f = Fixture::running("sleep 30");
    let mut ids = Vec::new();
    for text in ["Fix the login bug", "Write the docs", "Tune the cache"] {
        let node = f.spawn(None, None).await.unwrap();
        f.submit(
            &node.id,
            &format!(r#"<pasted_content id="x">{text}</pasted_content>"#),
        )
        .await;
        ids.push(node.base.id);
    }
    let mut names = Vec::new();
    for id in &ids {
        names.push(f.name_of(id).await);
    }
    assert_eq!(names, ["Fix Login Bug", "Write Docs", "Tune Cache"]);
}

#[tokio::test]
async fn a28_a_given_name_is_the_rail_name() {
    let f = Fixture::running("sleep 30");
    let node = f
        .spawn_named(Some("  fix refresh race "), None)
        .await
        .unwrap();
    assert_eq!(node.name, "fix refresh race");
    assert_eq!(f.name_of(&node.id).await, "fix refresh race");
}

#[tokio::test]
async fn a28_a_given_name_survives_the_first_prompt() {
    let f = Fixture::running("sleep 30");
    let node = f
        .spawn_named(Some("mine"), Some("fix the build"))
        .await
        .unwrap();
    f.submit(&node.id, "fix the build").await;
    assert_eq!(f.name_of(&node.id).await, "mine");
}

#[tokio::test]
async fn u6414a_an_app_named_agent_takes_its_first_prompt_name() {
    let f = Fixture::running("sleep 30");
    let cwd = f.dir.path().to_string_lossy().into_owned();
    let node = f
        .call(
            "agent.spawn",
            json!({"cwd": cwd, "prompt": "fix the build", "name": "Import", "appNamed": true}),
        )
        .await
        .unwrap();
    let node: RailNode = serde_json::from_value(node).unwrap();
    assert_eq!(node.name, "Import");
    f.submit(&node.id, "fix the build").await;
    assert_eq!(f.name_of(&node.id).await, "Fix Build");

    let mut ctx = f.ctx();
    ctx.actor = contracts::Actor {
        kind: contracts::ActorKind::Agent,
        id: node.id.clone(),
        parent: None,
    };
    f.agents
        .call(&ctx, "rail.rename", json!({"id": node.id, "name": "Mine"}))
        .await
        .unwrap();
    assert_eq!(f.name_of(&node.id).await, "Mine");

    let typed = f.spawn_named(Some("Typed"), None).await.unwrap();
    ctx.actor.id = typed.id.clone();
    let err = f
        .agents
        .call(
            &ctx,
            "rail.rename",
            json!({"id": typed.id, "name": "Theirs"}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::FORBIDDEN);
    assert_eq!(err.message, "the user named this row; keep its name");
}

#[tokio::test]
async fn a28_a_taken_name_gets_a_suffix() {
    let f = Fixture::running("sleep 30");
    let first = f.spawn_named(Some("docs"), None).await.unwrap();
    let second = f.spawn_named(Some("docs"), None).await.unwrap();
    let third = f.spawn_named(Some("docs"), None).await.unwrap();
    assert_eq!(first.name, "docs");
    assert_eq!(second.name, "docs 2");
    assert_eq!(third.name, "docs 3");
}

#[tokio::test]
async fn a28_a_bad_name_is_invalid_params() {
    let f = Fixture::running("sleep 30");
    for bad in ["", "   ", &"a".repeat(43), "two\nlines"] {
        let err = f.spawn_named(Some(bad), None).await.unwrap_err();
        assert_eq!(err.code, rpc::code::INVALID_PARAMS, "{bad:?}");
    }
    assert!(f.tree().await.is_empty());
}

#[tokio::test]
async fn a28_a_spawn_without_a_name_is_named_by_a9() {
    let f = Fixture::running("sleep 30");
    let node = f.spawn_named(None, None).await.unwrap();
    assert_eq!(node.name, "New Agent");
    f.submit(&node.id, "fix the build").await;
    assert_eq!(f.name_of(&node.id).await, "Fix Build");
}

#[tokio::test]
async fn a44_a_clarification_steer_names_no_agent() {
    let f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();

    f.submit(
        &node.id,
        "What should this Agent do?\n\nFind the intent and elicit what is missing, asking whom \
         `agent_context` names under `ask`. Then record a Work order with `agent_set_order`.",
    )
    .await;
    assert_eq!(f.name_of(&node.id).await, "New Agent");

    f.submit(&node.id, "fix the build").await;
    assert_eq!(f.name_of(&node.id).await, "Fix Build");
}

#[tokio::test]
async fn a2741a_first_prompt_and_rpc_share_the_committed_name_seam() {
    let f = Fixture::running("exec sleep 30");
    f.spawn_named(Some("Fix Build"), None).await.unwrap();
    let node = f.spawn(None, None).await.unwrap();
    let mut events = f.bus.subscribe();
    f.submit(&node.id, "fix the build").await;
    f.call("rail.rename", json!({"id":node.id,"name":"mine"}))
        .await
        .unwrap();
    assert_eq!(
        crate::common::renames(&mut events),
        [
            (node.id.clone(), "Fix Build 2".into()),
            (node.id.clone(), "mine".into())
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a2741a_unchanged_prompt_names_produce_no_change() {
    for case in [
        "no words",
        "same name",
        "later prompt",
        "explicit spawn",
        "explicit rename",
        "starting rename",
        "Door",
        "Clarification",
    ] {
        let f = std::sync::Arc::new(Fixture::running("exec sleep 30"));
        let barrier = f.workstream("barrier", None).await;
        let id = match case {
            "explicit spawn" => f.spawn_named(Some("mine"), None).await.unwrap().base.id,
            "starting rename" => {
                let config = hold_starts(&f);
                let spawning = {
                    let f = std::sync::Arc::clone(&f);
                    tokio::spawn(async move { f.spawn(None, None).await })
                };
                let tree = f
                    .until(|tree| {
                        tree.iter()
                            .any(|n| n.kind() == contracts::agent::NodeKind::Agent)
                    })
                    .await;
                let id = tree
                    .iter()
                    .find(|n| n.kind() == contracts::agent::NodeKind::Agent)
                    .unwrap()
                    .id
                    .clone();
                f.call("rail.rename", json!({"id":id,"name":"mine"}))
                    .await
                    .unwrap();
                release(config).await;
                spawning.await.unwrap().unwrap();
                id
            }
            "Door" => {
                f.call("rail.startDoor", json!({"id":barrier}))
                    .await
                    .unwrap();
                barrier.clone()
            }
            _ => f.spawn(None, None).await.unwrap().base.id,
        };
        match case {
            "later prompt" => f.submit(&id, "first name").await,
            "explicit rename" => {
                f.call("rail.rename", json!({"id":id,"name":"mine"}))
                    .await
                    .unwrap();
            }
            _ => {}
        }
        // Attach after setup naming; only the guarded prompt belongs to this window.
        let mut events = f.bus.subscribe();
        let prompt = match case {
            "no words" => "please, the...",
            "same name" => "new agent",
            "Clarification" => {
                "What should this Agent do?\n\nFind the intent and elicit what is missing, asking whom `agent_context` names under `ask`. Then record a Work order with `agent_set_order`."
            }
            _ => "fix the build",
        };
        f.submit(&id, prompt).await;
        assert!(crate::common::renames(&mut events).is_empty(), "{case}");
        let mut expected = Vec::new();
        if matches!(case, "no words" | "Clarification") {
            f.submit(&id, "fix the build").await;
            if case == "Clarification" {
                expected.push((id.clone(), "Fix Build".into()));
            }
        }
        f.call(
            "rail.rename",
            json!({"id":barrier,"name":"observation-end"}),
        )
        .await
        .unwrap();
        expected.push((barrier, "observation-end".into()));
        assert_eq!(crate::common::renames(&mut events), expected, "{case}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a4688a_a_parked_prompt_while_off_consumes_its_naming_opportunity() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let enabled = Arc::new(AtomicBool::new(false));
    let switch = Arc::clone(&enabled);
    let fixture = Fixture::running_switched("sleep 30", move || switch.load(Ordering::SeqCst));
    let f = Arc::new(fixture);
    let config = hold_starts(&f);
    let spawning = {
        let f = Arc::clone(&f);
        tokio::spawn(async move { f.spawn(None, None).await })
    };
    let tree = f.until(|tree| !tree.is_empty()).await;
    let id = tree[0].id.clone();
    let before = tree[0].name.clone();
    f.submit(&id, "Fix the refresh race").await;
    let mut events = f.bus.subscribe();
    release(config).await;
    spawning.await.unwrap().unwrap();
    enabled.store(true, Ordering::SeqCst);
    f.submit(&id, "now write the docs").await;
    assert_eq!(f.name_of(&id).await, before);
    while let Ok(event) = events.try_recv() {
        assert!(!matches!(
            event.data,
            contracts::EventData::RailRenamed { .. }
        ));
    }
    f.call("agent.stop", json!({"id":id})).await.unwrap();
}

const TITLED: &str = "Printing public MakerWorld models";

impl Fixture {
    /// Claude Code's `ai-title` for conversation `session`, appended to its transcript.
    fn write_title(&self, session: &str, title: &str) {
        use std::io::Write;
        let cwd = self.dir.path().canonicalize().unwrap();
        let project: String = cwd
            .to_string_lossy()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let path = self
            .dir
            .path()
            .join("projects")
            .join(project)
            .join(format!("{session}.jsonl"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        writeln!(file, "{}", json!({"type":"ai-title","aiTitle":title})).unwrap();
    }

    /// The Agent's conversation starts, so its Signals can reach the transcript.
    async fn start_conversation(&self, id: &str, session: &str) {
        let payload = json!({"hook_event_name": "SessionStart", "session_id": session});
        let attempt = self.attempt(id).await;
        self.call(
            "agent.signal",
            json!({"id": id, "attempt": attempt, "payload": payload}),
        )
        .await
        .unwrap();
    }

    async fn signal_on(&self, id: &str) {
        let payload = json!({"hook_event_name": "Stop"});
        let attempt = self.attempt(id).await;
        self.call(
            "agent.signal",
            json!({"id": id, "attempt": attempt, "payload": payload}),
        )
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn a9_the_first_session_title_renames_a_row_automatic_naming_named() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let enabled = Arc::new(AtomicBool::new(true));
    let switch = Arc::clone(&enabled);
    let f = Fixture::running_switched("sleep 30", move || switch.load(Ordering::SeqCst));
    let session = |n: u8| format!("{n}1111111-1111-4111-8111-111111111111");

    // The first title renames; a second never does.
    let auto = f.spawn(None, None).await.unwrap().base.id;
    f.start_conversation(&auto, &session(1)).await;
    f.submit(
        &auto,
        "/compose /intent I would like to get the printer working",
    )
    .await;
    assert_eq!(f.name_of(&auto).await, "Would Like Get");
    f.signal_on(&auto).await;
    assert_eq!(f.name_of(&auto).await, "Would Like Get");
    f.write_title(&session(1), TITLED);
    f.signal_on(&auto).await;
    assert_eq!(f.name_of(&auto).await, "Printing Public MakerWorld Models");
    f.write_title(&session(1), "Something else entirely");
    f.signal_on(&auto).await;
    assert_eq!(f.name_of(&auto).await, "Printing Public MakerWorld Models");

    // A row the user named keeps its name.
    let user = f.spawn(None, None).await.unwrap().base.id;
    f.start_conversation(&user, &session(2)).await;
    f.submit(&user, "fix the build").await;
    f.call("rail.rename", json!({"id": user, "name": "Mine"}))
        .await
        .unwrap();
    f.write_title(&session(2), TITLED);
    f.signal_on(&user).await;
    assert_eq!(f.name_of(&user).await, "Mine");

    // A row the Agent renamed itself keeps its name.
    let own = f.spawn(None, None).await.unwrap().base.id;
    f.start_conversation(&own, &session(3)).await;
    f.submit(&own, "fix the build").await;
    let mut ctx = f.ctx();
    ctx.actor = contracts::Actor {
        kind: contracts::ActorKind::Agent,
        id: own.clone(),
        parent: None,
    };
    f.agents
        .call(&ctx, "rail.rename", json!({"id": own, "name": "Own"}))
        .await
        .unwrap();
    f.write_title(&session(3), TITLED);
    f.signal_on(&own).await;
    assert_eq!(f.name_of(&own).await, "Own");

    // A row spawned with a name keeps it.
    let given = f.spawn_named(Some("Given"), None).await.unwrap().base.id;
    f.start_conversation(&given, &session(4)).await;
    f.submit(&given, "fix the build").await;
    f.write_title(&session(4), TITLED);
    f.signal_on(&given).await;
    assert_eq!(f.name_of(&given).await, "Given");

    // Automatic renaming off at the first prompt: turning it on later replays no title.
    enabled.store(false, Ordering::SeqCst);
    let off = f.spawn(None, None).await.unwrap().base.id;
    f.start_conversation(&off, &session(5)).await;
    f.submit(&off, "fix the build").await;
    enabled.store(true, Ordering::SeqCst);
    f.write_title(&session(5), TITLED);
    f.signal_on(&off).await;
    assert_eq!(f.name_of(&off).await, "New Agent");
}

impl Fixture {
    /// `agent.restartMode` starts the row and its conversation `session` begins.
    async fn restart(&self, id: &str, session: &str) {
        let ctx = self.ctx();
        let params = serde_json::from_value(json!({"id": id, "request": "start"})).unwrap();
        let (restarted, _) = tokio::join!(
            self.agents
                .restart_mode(&ctx, &params, std::time::Duration::from_secs(5)),
            async {
                loop {
                    let started = self
                        .tree()
                        .await
                        .into_iter()
                        .any(|n| n.id == id && n.attempt().is_some());
                    if started {
                        self.start_conversation(id, session).await;
                        return;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
            }
        );
        restarted.unwrap();
    }

    async fn agent_rename_is_refused(&self, id: &str) {
        let mut ctx = self.ctx();
        ctx.actor = contracts::Actor {
            kind: contracts::ActorKind::Agent,
            id: id.into(),
            parent: None,
        };
        let err = self
            .agents
            .call(&ctx, "rail.rename", json!({"id": id, "name": "Theirs"}))
            .await
            .unwrap_err();
        assert_eq!(err.code, rpc::code::FORBIDDEN, "{id}");
        assert_eq!(err.message, "the user named this row; keep its name");
    }

    /// A user `rail.rename` works, and the Agent's own is still refused after it.
    async fn user_rename_keeps_mark(&self, id: &str) {
        self.call("rail.rename", json!({"id": id, "name": "Theirs"}))
            .await
            .unwrap();
        assert_eq!(self.name_of(id).await, "Theirs");
        self.agent_rename_is_refused(id).await;
    }
}

#[tokio::test]
async fn un1a_every_user_typed_name_is_marked() {
    let f = Fixture::running("sleep 30");
    let owner = f.spawn(None, None).await.unwrap();
    let source = f.spawn_as(&owner.id, None).await.unwrap();
    let row = |call: &'static str, params: serde_json::Value| {
        let f = &f;
        async move {
            f.call(call, params).await.unwrap()["id"]
                .as_str()
                .unwrap()
                .to_owned()
        }
    };
    let typed = [
        row("agent.spawn", json!({"cwd": f.dir.path(), "name": "Typed"})).await,
        row("rail.createWorkstream", json!({"name": "Stream"})).await,
        row(
            "agent.createMode",
            json!({"name": "Planner", "prompt": "plan"}),
        )
        .await,
        row(
            "agent.saveAsMode",
            json!({"id": source.id, "name": "Saved"}),
        )
        .await,
    ];
    for id in &typed {
        f.agent_rename_is_refused(id).await;
    }

    // UN1d: neither the first prompt, the `ai-title` nor a restart renames a Mode.
    for (n, id) in [&typed[2], &typed[3]].into_iter().enumerate() {
        let want = f.name_of(id).await;
        let session = format!("{}2222222-2222-4222-8222-222222222222", n + 1);
        let mut events = f.bus.subscribe();
        f.restart(id, &session).await;
        f.submit(id, "fix the build").await;
        f.write_title(&session, TITLED);
        f.signal_on(id).await;
        assert_eq!(f.name_of(id).await, want, "{id}");
        assert!(crate::common::renames(&mut events).is_empty(), "{id}");
        f.user_rename_keeps_mark(id).await;
    }
}

#[tokio::test]
async fn un1c_a_named_mode_spawn_keeps_its_name() {
    let f = Fixture::running("sleep 30");
    let owner = f.spawn(None, None).await.unwrap();
    let mut ctx = f.ctx();
    ctx.actor = contracts::Actor {
        kind: contracts::ActorKind::Agent,
        id: owner.id.clone(),
        parent: None,
    };
    let mode = f
        .agents
        .call(
            &ctx,
            "agent.spawn",
            json!({
                "cwd": f.dir.path(), "role": "mode", "parent": owner.id,
                "name": "Answer Quick Choices From Phone", "prompt": "plan the phone answers",
            }),
        )
        .await
        .unwrap();
    let id = mode["id"].as_str().unwrap().to_owned();
    let f = f.reopen();
    let session = "11111111-1111-4111-8111-111111111111";
    f.restart(&id, session).await;
    f.submit(&id, "fix the build").await;
    f.write_title(session, TITLED);
    f.signal_on(&id).await;
    assert_eq!(f.name_of(&id).await, "Answer Quick Choices From Phone");
    f.user_rename_keeps_mark(&id).await;
}
