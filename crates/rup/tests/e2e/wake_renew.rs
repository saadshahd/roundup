use contracts::ActorKind;
use serde_json::{Value, json};

use super::wake::{
    MINUTE_MS, STOP, ask, ask_within, drive, notes, null_due_env, scene, still, stored_dues,
};
use super::{actor, agent_in_as, client_as};

async fn wake_waits(user: &rpc::Client, waiter: &str) -> Vec<Value> {
    let tree = user.request("rail.tree", json!({})).await.unwrap();
    let node = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == waiter)
        .unwrap()
        .clone();
    let waits = node["waits"]
        .as_array()
        .or_else(|| node["door"]["waits"].as_array())
        .cloned()
        .unwrap_or_default();
    waits
        .into_iter()
        .filter(|wait| wait["kind"] == "wake")
        .collect()
}

#[tokio::test]
async fn rpw1_a_repeat_keeps_the_id_and_saves_no_second_request() {
    let s = scene(&[]).await;
    let first = ask(&s.as_w, &[&s.a, &s.b], false).await.unwrap();
    let again = ask(&s.as_w, &[&s.b, &s.a], false).await.unwrap();
    assert_eq!(again["id"], first["id"]);
    assert_eq!(again["fired"], false);
    ask(&s.as_w, &[&s.a, &s.b], false).await.unwrap();
    assert_eq!(wake_waits(&s.user, &s.w).await.len(), 1);
}

#[tokio::test]
async fn rpw1_rail_tree_shows_one_wait_and_one_wake_message_follows() {
    let s = scene(&[]).await;
    for _ in 0..3 {
        ask(&s.as_w, &[&s.a], false).await.unwrap();
    }
    let waits = wake_waits(&s.user, &s.w).await;
    assert_eq!(waits.len(), 1, "{waits:?}");
    assert_eq!(waits[0]["endable"], true);
    drive(&s.user, &s.a, STOP).await;
    assert_eq!(notes(&s.user, &s.w, "[wake]", 1).await.len(), 1);
    still(&s.user, &s.w, "[wake]", 1).await;
    assert!(wake_waits(&s.user, &s.w).await.is_empty());
}

#[tokio::test]
async fn rpw1_two_calls_at_one_moment_leave_one_request() {
    let s = scene(&[]).await;
    let forward = [s.a.as_str(), s.b.as_str()];
    let backward = [s.b.as_str(), s.a.as_str()];
    let (one, two) = tokio::join!(
        ask(&s.as_w, &forward, false),
        ask(&s.as_w, &backward, false)
    );
    assert_eq!(one.unwrap()["id"], two.unwrap()["id"]);
    assert_eq!(wake_waits(&s.user, &s.w).await.len(), 1);
}

#[tokio::test]
async fn rpw1_two_waiters_hold_one_request_each() {
    let s = scene(&[]).await;
    let other = agent_in_as(&s.project, &s.w).await;
    let as_other = client_as(&s.project, actor(ActorKind::Agent, &other)).await;
    let mine = ask(&s.as_w, &[&s.a], false).await.unwrap();
    let theirs = ask(&as_other, &[&s.a], false).await.unwrap();
    assert_ne!(mine["id"], theirs["id"]);
    assert_eq!(wake_waits(&s.user, &s.w).await.len(), 1);
    assert_eq!(wake_waits(&s.user, &other).await.len(), 1);
}

#[tokio::test]
async fn rpw2_a_repeat_whose_condition_holds_fires_at_once() {
    let s = scene(&[]).await;
    let first = ask(&s.as_w, &[&s.a], false).await.unwrap();
    assert_eq!(first["fired"], false);
    drive(&s.user, &s.a, STOP).await;
    assert_eq!(notes(&s.user, &s.w, "[wake]", 1).await.len(), 1);
    let again = ask(&s.as_w, &[&s.a], false).await.unwrap();
    assert_eq!(again["fired"], true);
    assert_ne!(again["id"], first["id"]);
}

#[tokio::test]
async fn rpw4_a_renewed_due_time_survives_a_kill() {
    let clock = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(clock.path(), "1000000").unwrap();
    let env = null_due_env(&clock);
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let mut s = scene(&env).await;
    let first = ask_within(&s.as_w, &[&s.a], 30).await.unwrap();
    std::fs::write(clock.path(), (1_000_000 + MINUTE_MS).to_string()).unwrap();
    let again = ask_within(&s.as_w, &[&s.a], 5).await.unwrap();
    assert_eq!(again["id"], first["id"]);

    s.project.crash();
    s.project.restart(&env);
    let user = s.project.client().await;
    assert_eq!(
        stored_dues(&s.project),
        vec![Some(1_000_000 + MINUTE_MS + 5 * MINUTE_MS)]
    );
    assert_eq!(wake_waits(&user, &s.w).await.len(), 1);
}

#[tokio::test]
async fn rpw4_a_renewed_request_fires_once_after_the_restart() {
    let clock = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(clock.path(), "1000000").unwrap();
    let env = null_due_env(&clock);
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let mut s = scene(&env).await;
    ask_within(&s.as_w, &[&s.a], 30).await.unwrap();
    ask_within(&s.as_w, &[&s.a], 5).await.unwrap();

    s.project.crash();
    std::fs::write(clock.path(), (1_000_000 + 5 * MINUTE_MS).to_string()).unwrap();
    s.project.restart(&env);
    let user = s.project.client().await;
    assert_eq!(notes(&user, &s.w, "[wake] deadline", 1).await.len(), 1);
    s.project.crash();
    s.project.restart(&env);
    let user = s.project.client().await;
    still(&user, &s.w, "[wake]", 1).await;
}
