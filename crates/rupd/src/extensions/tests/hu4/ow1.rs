use std::time::Duration;

use contracts::extension::{ApproveParams, Capability};
use serde_json::{Value, json};

use super::super::{Fx, extensions, with};

const HUM: &str = r#"export function register(on) {
  on("action", { name: "user.hum", label: "Hum" }, async () => ({}));
}
"#;

async fn hum(grant: bool) -> Fx {
    let fx = with(|root| {
        let dir = extensions(root).join("hum");
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = json!({"name": "hum", "module": "index.mjs", "permissions": [], "uses": ["service", "todos.own"]});
        std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
        std::fs::write(dir.join("index.mjs"), HUM).unwrap();
    })
    .await;
    fx.listed(&["user.hum"]).await;
    let mut uses = vec![Capability::Service];
    if grant {
        uses.push(Capability::TodosOwn);
    }
    let approve = ApproveParams {
        dir: "hum".into(),
        name: "hum".into(),
        uses,
    };
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..200 {
        if fx.daemon.extensions.approve(approve.clone()).is_ok() {
            break;
        }
        tick.tick().await;
    }
    for _ in 0..200 {
        if fx.daemon.extensions.is_live("ext:hum")
            && fx.daemon.extensions.may_own_todos("ext:hum") == grant
        {
            break;
        }
        tick.tick().await;
    }
    fx
}

async fn assign(fx: &Fx, owner: &str) -> Value {
    let mut user = fx.user().await;
    let id = user.call("todo.create", json!({"title": "t"})).await["result"]["id"].clone();
    user.call(
        "todo.assign",
        json!({"id": id, "owner": {"kind": "ext", "id": owner}}),
    )
    .await
}

#[tokio::test]
async fn ow1_a_bare_extension_dir_is_refused_naming_ext_hum() {
    let fx = hum(true).await;
    let reply = assign(&fx, "hum").await;
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(message.contains("unknown extension id \"hum\""), "{reply}");
    assert!(message.contains("the id is \"ext:hum\""), "{reply}");
    let unknown = assign(&fx, "nope").await;
    let message = unknown["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("unknown extension id \"nope\""),
        "{unknown}"
    );
    assert!(!message.contains("the id is"), "{unknown}");
}

#[tokio::test]
async fn ow1_an_ungranted_extension_owner_names_the_missing_grant() {
    let fx = hum(false).await;
    let reply = assign(&fx, "ext:hum").await;
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(message == "extension ext:hum lacks todos.own", "{reply}");
    assert!(!message.contains("unknown extension id"), "{reply}");
}

#[tokio::test]
async fn ow1_the_ext_prefixed_id_sets_the_owner() {
    let fx = hum(true).await;
    let reply = assign(&fx, "ext:hum").await;
    assert_eq!(reply["result"]["owner"]["id"], "ext:hum", "{reply}");
}

#[tokio::test]
async fn hu108_an_unknown_extension_id_is_named_not_blamed_on_todos_own() {
    let fx = hum(true).await;
    let reply = assign(&fx, "hum").await;
    assert_eq!(reply["error"]["code"], -32602, "{reply}");
    assert_eq!(
        reply["error"]["message"], "unknown extension id \"hum\"; the id is \"ext:hum\"",
        "{reply}"
    );
    assert!(
        !reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("todos.own")
    );
}

#[tokio::test]
async fn hu108_an_extension_without_todos_own_is_named() {
    let fx = hum(false).await;
    let reply = assign(&fx, "ext:hum").await;
    assert_eq!(
        reply["error"]["message"], "extension ext:hum lacks todos.own",
        "{reply}"
    );
}

#[tokio::test]
async fn hu108_todo_create_answers_the_same_two_errors() {
    let fx = hum(true).await;
    let mut user = fx.user().await;
    let reply = user
        .call(
            "todo.create",
            json!({"title": "t", "owner": {"kind": "ext", "id": "hum"}}),
        )
        .await;
    assert_eq!(
        reply["error"]["message"], "unknown extension id \"hum\"; the id is \"ext:hum\"",
        "{reply}"
    );
    let fx = hum(false).await;
    let mut user = fx.user().await;
    let reply = user
        .call(
            "todo.create",
            json!({"title": "t", "owner": {"kind": "ext", "id": "ext:hum"}}),
        )
        .await;
    assert_eq!(
        reply["error"]["message"], "extension ext:hum lacks todos.own",
        "{reply}"
    );
}

#[tokio::test]
async fn hu108_the_skill_example_owner_is_accepted() {
    let skill = include_str!("../../../../../../extensions/hum/skills/hum/SKILL.md");
    let line = skill
        .lines()
        .find(|line| line.contains("\"owner\""))
        .expect("the skill holds an owner example");
    let example: Value = serde_json::from_str(line).unwrap();
    let fx = hum(true).await;
    let mut user = fx.user().await;
    let id = user.call("todo.create", json!({"title": "t"})).await["result"]["id"].clone();
    let reply = user
        .call("todo.assign", json!({"id": id, "owner": example["owner"]}))
        .await;
    assert_eq!(reply["result"]["owner"]["id"], "ext:hum", "{reply}");
}
