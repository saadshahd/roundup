use crate::ep12_extension_mode_node::Fx;
use serde_json::{Value, json};
use std::time::Duration;

const USES: &[&str] = &["panel", "agents.place"];

fn group(key: &str, name: &str) -> Value {
    json!({"key": key, "name": name})
}

async fn the_group(fx: &Fx, ready: impl Fn(&Value) -> bool) -> Value {
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..200 {
        tick.tick().await;
        let found = fx
            .daemon
            .tree()
            .await
            .into_iter()
            .find(|node| node["kind"] == "group" && ready(node));
        if let Some(found) = found {
            return found;
        }
    }
    panic!("the group never became ready");
}

fn calls(fx: &Fx) -> usize {
    let log = fx.daemon_base().join("one-shot");
    std::fs::read_to_string(log).map_or(0, |text| text.lines().filter(|l| !l.is_empty()).count())
}

async fn calls_reach(fx: &Fx, n: usize) {
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..100 {
        tick.tick().await;
        if calls(fx) == n {
            break;
        }
    }
}

fn shorts(group: &Value) -> Vec<String> {
    group["short_names"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap().to_owned())
        .collect()
}

const LONG: &str = "#1512 Fix login when the token expires";

#[tokio::test]
async fn hu151_the_first_name_is_made_at_once() {
    let fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    fx.spawn_as("hum", &json!({"group": group("1512", LONG)}))
        .await;
    let node = the_group(&fx, |_| true).await;
    assert_eq!(shorts(&node), ["#1512 Fix login when the"]);
    assert_eq!(node["name"], "#1512 Fix login when the");
}

#[tokio::test]
async fn hu151_one_call_replaces_the_first_name() {
    let fx = Fx::start_env(
        &[("hum", USES)],
        &[(
            "FAKE_CLAUDE_GROUP_NAMES",
            r##"["#1512 Login fix","#1512 Fix login when it expires and more","#1512 Login"]"##,
        )],
    )
    .await;
    fx.granted("hum", USES).await;
    fx.spawn_as("hum", &json!({"group": group("1512", LONG)}))
        .await;
    let node = the_group(&fx, |n| shorts(n).len() > 1).await;
    assert_eq!(shorts(&node), ["#1512 Login fix", "#1512 Login"]);
    assert_eq!(calls(&fx), 1);
}

#[tokio::test]
async fn hu151_the_node_carries_a_short_name_and_the_full_name() {
    let fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    fx.spawn_as("hum", &json!({"group": group("1512", LONG)}))
        .await;
    let node = the_group(&fx, |_| true).await;
    assert!(!shorts(&node).is_empty());
    assert_eq!(node["full_name"], LONG);
}

#[tokio::test]
async fn hu151_a_failed_call_keeps_the_first_name_and_is_not_repeated() {
    let mut fx = Fx::start(&[("hum", USES)]).await;
    fx.granted("hum", USES).await;
    fx.spawn_as("hum", &json!({"group": group("1512", LONG)}))
        .await;
    calls_reach(&fx, 1).await;
    assert_eq!(calls(&fx), 1);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let node = the_group(&fx, |_| true).await;
    assert_eq!(shorts(&node), ["#1512 Fix login when the"]);
    fx.spawn_as("hum", &json!({"group": group("1512", LONG)}))
        .await;
    fx.restart().await;
    fx.spawn_as("hum", &json!({"group": group("1512", LONG)}))
        .await;
    assert_eq!(calls(&fx), 1);
}

#[tokio::test]
async fn hu151_the_call_runs_once_per_key() {
    let fx = Fx::start_env(
        &[("hum", USES)],
        &[("FAKE_CLAUDE_GROUP_NAMES", r##"["#1512 Login fix"]"##)],
    )
    .await;
    fx.granted("hum", USES).await;
    fx.spawn_as("hum", &json!({"group": group("1512", LONG)}))
        .await;
    the_group(&fx, |n| n["name"] == "#1512 Login fix").await;
    fx.spawn_as("hum", &json!({"group": group("1512", "#1512 Renamed")}))
        .await;
    fx.spawn_as("hum", &json!({"group": group("7", "#7 Other")}))
        .await;
    calls_reach(&fx, 2).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(calls(&fx), 2);
    let node = the_group(&fx, |n| n["full_name"] == "#1512 Renamed").await;
    assert_eq!(shorts(&node), ["#1512 Login fix"]);
}

#[tokio::test]
async fn hu151_the_names_survive_a_restart() {
    let mut fx = Fx::start_env(
        &[("hum", USES)],
        &[("FAKE_CLAUDE_GROUP_NAMES", r##"["#1512 Login fix"]"##)],
    )
    .await;
    fx.granted("hum", USES).await;
    fx.spawn_as("hum", &json!({"group": group("1512", LONG)}))
        .await;
    the_group(&fx, |n| n["name"] == "#1512 Login fix").await;
    fx.restart().await;
    let node = the_group(&fx, |_| true).await;
    assert_eq!(shorts(&node), ["#1512 Login fix"]);
    assert_eq!(calls(&fx), 1);
}
