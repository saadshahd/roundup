#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use child_run::Run;
use serde_json::{Value, json};

const BLOCK: &str = "pick 1 under “Colors”";

async fn door(run: &Run, name: &str) -> String {
    let made = run
        .user
        .request(
            "rail.createWorkstream",
            json!({"name": name, "parent": null}),
        )
        .await
        .unwrap();
    made["id"].as_str().unwrap().to_owned()
}

async fn pad(run: &Run, agent: &str, home: &str) {
    write(run, agent).await;
    run.user
        .request("pad.move", json!({"name": "notes", "home": home}))
        .await
        .unwrap();
}

async fn write(run: &Run, agent: &str) {
    let text = format!("## Colors\n\n````pick\nagent: {agent}\n--- Red\n--- Blue\n````\n");
    let method = if run
        .user
        .request("pad.read", json!({"name": "notes"}))
        .await
        .is_ok()
    {
        "pad.write"
    } else {
        "pad.create"
    };
    run.user
        .request(method, json!({"name": "notes", "text": text}))
        .await
        .unwrap();
}

async fn pick(run: &Run, only: Option<Vec<&str>>) -> Value {
    let mut params = json!({"name": "notes", "block": BLOCK, "letter": "B", "body": "picked B"});
    if let Some(only) = only {
        params["only"] = json!(only);
    }
    run.user.request("pad.pick", params).await.unwrap()
}

async fn notes(run: &Run, to: &str) -> usize {
    run.user
        .request("message.list", json!({"to": to}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["body"] == "picked B")
        .count()
}

#[tokio::test]
async fn pk15_a_pick_sends_one_note_to_each_of_two_doors() {
    let run = Run::start().await;
    let named = door(&run, "Alpha").await;
    let home = door(&run, "Beta").await;
    pad(&run, "alpha", &home).await;
    let picked = pick(&run, None).await;
    assert_eq!(picked["doors"].as_array().unwrap().len(), 2);
    assert_eq!(notes(&run, &named).await, 1);
    assert_eq!(notes(&run, &home).await, 1);
}

#[tokio::test]
async fn pk15_the_same_door_gets_one_note() {
    let run = Run::start().await;
    let both = door(&run, "Alpha").await;
    pad(&run, "alpha", &both).await;
    let picked = pick(&run, None).await;
    assert_eq!(picked["doors"].as_array().unwrap().len(), 1);
    assert_eq!(notes(&run, &both).await, 1);
}

#[tokio::test]
async fn pk15_a_failed_copy_retries_only_the_failed_door() {
    let run = Run::start().await;
    let named = door(&run, "Alpha").await;
    let home = door(&run, "Beta").await;
    pad(&run, "alpha", &home).await;
    let retried = pick(&run, Some(vec![home.as_str()])).await;
    assert_eq!(retried["doors"].as_array().unwrap().len(), 1);
    assert_eq!(notes(&run, &home).await, 1);
    assert_eq!(notes(&run, &named).await, 0);
}

#[tokio::test]
async fn pk15_a_missing_door_leaves_the_other_and_a_pick_with_neither_is_recorded_and_sends_nothing()
 {
    let run = Run::start().await;
    let named = door(&run, "Alpha").await;
    let home = door(&run, "Beta").await;

    write(&run, "alpha").await;
    let agent_only = pick(&run, None).await;
    assert_eq!(agent_only["doors"].as_array().unwrap().len(), 1);
    assert_eq!(notes(&run, &named).await, 1);

    pad(&run, "nobody", &home).await;
    let home_only = pick(&run, None).await;
    assert_eq!(home_only["doors"].as_array().unwrap().len(), 1);
    assert_eq!(notes(&run, &home).await, 1);

    write(&run, "nobody").await;
    run.user
        .request("pad.move", json!({"name": "notes", "home": null}))
        .await
        .unwrap();
    let neither = pick(&run, None).await;
    assert!(neither["doors"].as_array().unwrap().is_empty());
    assert_eq!(neither["pad"]["picks"].as_array().unwrap().len(), 1);
    assert_eq!(notes(&run, &named).await, 1);
    assert_eq!(notes(&run, &home).await, 1);
}
