use std::time::Duration;

use rpc::code;
use serde_json::json;

use super::{Fx, action, extensions, with};

fn commanding(root: &std::path::Path, folder: &str, js: &str) {
    let dir = extensions(root).join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({
        "name": folder,
        "module": "index.mjs",
        "permissions": ["store"],
        "commands": [{
            "name": "report",
            "summary": "Report how a step ended",
            "args": [{"key": "step", "type": "string", "required": true}]
        }]
    });
    std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.join("index.mjs"), js).unwrap();
}

#[tokio::test]
async fn hu61_an_extension_named_as_a_builtin_noun_is_refused() {
    let mut fx = with(|root| {
        commanding(
            root,
            "todo",
            &action("todo.report", "return { done: true };"),
        )
    })
    .await;
    let problems = fx.problems_after(Duration::from_millis(1500)).await;
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].0, "todo");
    assert!(
        problems[0].1.contains("built-in rup command"),
        "{problems:?}"
    );
    let mut user = fx.user().await;
    let rows = user.call("action.userList", json!(null)).await;
    assert_eq!(rows["result"], json!([]));
}

#[tokio::test]
async fn hu61_an_agent_runs_an_extension_command_as_itself() {
    let fx = with(|root| {
        commanding(
            root,
            "hum",
            &action(
                "hum.report",
                "await $.store.set({ key: 'step', value: e.args.step }); return { done: true };",
            ),
        )
    })
    .await;
    let rows = fx.listed(&["hum.report"]).await;
    assert_eq!(rows[0]["summary"], "Report how a step ended");
    assert_eq!(rows[0]["args"][0]["key"], "step");
    let mut agent = fx.user().await;
    agent
        .call(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":"7","parent":null}}),
        )
        .await;
    let reply = agent
        .call(
            "action.run",
            json!({"name":"hum.report","args":[{"key":"step","value":"s1"}]}),
        )
        .await;
    assert_eq!(reply["result"]["status"], "done", "{reply}");
    let missing = agent.call("action.run", json!({"name":"hum.report"})).await;
    assert_eq!(missing["error"]["code"], code::INVALID_PARAMS, "{missing}");
}

async fn hum_with_no_app() -> Fx {
    let fx = with(|root| {
        commanding(
            root,
            "hum",
            &action(
                "hum.report",
                "await $.store.set({ key: 'step', value: e.args.step }); return { done: true };",
            ),
        )
    })
    .await;
    fx.listed(&["hum.report"]).await;
    fx
}

#[tokio::test]
async fn hu137_an_extension_command_runs_with_no_app() {
    let fx = hum_with_no_app().await;
    let mut user = fx.user().await;
    let reply = user
        .call(
            "action.run",
            json!({"name":"hum.report","args":[{"key":"step","value":"s1"}]}),
        )
        .await;
    assert_eq!(reply["result"]["status"], "done", "{reply}");
}

#[tokio::test]
async fn hu137_rup_help_lists_extension_commands_with_no_app() {
    let fx = hum_with_no_app().await;
    let mut user = fx.user().await;
    let reply = user
        .call("action.list", json!({"extensionsOnly": true}))
        .await;
    let rows = reply["result"]
        .as_array()
        .unwrap_or_else(|| panic!("{reply}"));
    assert_eq!(rows.len(), 1, "{reply}");
    assert_eq!(rows[0]["name"], "hum.report");
    assert_eq!(rows[0]["summary"], "Report how a step ended");
}

#[tokio::test]
async fn hu137_action_list_without_the_parameter_still_needs_the_app() {
    let fx = hum_with_no_app().await;
    let mut user = fx.user().await;
    for params in [json!(null), json!({}), json!({"extensionsOnly": false})] {
        let reply = user.call("action.list", params).await;
        assert_eq!(reply["error"]["code"], code::APP_CLOSED, "{reply}");
    }
}
