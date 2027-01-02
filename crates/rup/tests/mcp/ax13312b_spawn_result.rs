use super::*;

const ASK: &str = "repair the flaky refresh test";
const DONE: &str = "the refresh test passes ten times";
const LIMIT: &str = "touch no other module";
const PROMPT: &str = "start from the failing run in CI";

async fn spawned_child() -> (Served, Client, Shim, Value) {
    let served = Served::start("#!/bin/sh\nsleep 30\n", &[]).await;
    let client = rpc::Client::connect(&served.socket()).await.unwrap();
    let cwd = served.dir.path().to_string_lossy().into_owned();
    let caller = client
        .request(
            "agent.spawn",
            json!({"cwd": cwd, "prompt": null, "parent": null}),
        )
        .await
        .unwrap();
    let caller = caller["id"].as_str().unwrap().to_owned();
    let shim = spawn_shim(&served.socket(), &caller).await;
    let spawned = shim
        .call(
            "agent_spawn",
            json!({
                "cwd": cwd,
                "role": "job",
                "name": "flaky refresh",
                "prompt": PROMPT,
                "order": {"kind": "work", "ask": ASK, "done": DONE, "limits": [LIMIT]},
            }),
        )
        .await;
    assert_eq!(spawned.is_error, Some(false), "{spawned:?}");
    (served, client, shim, text(&spawned))
}

#[tokio::test(flavor = "multi_thread")]
async fn ax13312b_a_spawn_result_holds_no_order_text() {
    let (_served, _client, _shim, result) = spawned_child().await;
    let keys: Vec<&str> = result
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    for key in ["id", "name", "status", "link"] {
        assert!(keys.contains(&key), "{key} in {result}");
    }
    assert_eq!(result["name"], "flaky refresh");
    let raw = result.to_string();
    for words in [ASK, DONE, LIMIT, PROMPT] {
        assert!(!raw.contains(words), "{words} in {raw}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ax13312b_the_order_is_still_read_through_progress() {
    let (_served, client, shim, result) = spawned_child().await;
    let id = result["id"].as_str().unwrap();
    let tree = client.request("rail.tree", Value::Null).await.unwrap();
    let row = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == id)
        .unwrap()
        .to_string();
    for words in [ASK, DONE, LIMIT] {
        assert!(row.contains(words), "{words} in {row}");
    }
    let progress = shim
        .call("message_progress", json!({"id": id, "order": true}))
        .await;
    assert_eq!(progress.is_error, Some(false), "{progress:?}");
    let raw = text(&progress).to_string();
    for words in [ASK, DONE, LIMIT] {
        assert!(raw.contains(words), "{words} in {raw}");
    }
}
