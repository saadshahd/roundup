#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[allow(dead_code)]
#[path = "support/door_terminals.rs"]
mod door_terminals;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use child_run::{BOUND, Run};
use rpc::Client;
use serde_json::{Value, json};

const BASE: &str =
    "Read Pad `plan` with `pad_read` first: it holds the detail this order leaves out.";

fn order(done: &str) -> Value {
    json!({"kind":"work","title":"Build it","ask":"build","done":done,"limits":["touch nothing else"]})
}

async fn identified(run: &Run, id: &str) -> Client {
    let client = Client::connect(&run.daemon.socket).await.unwrap();
    client
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":id,"parent":null}}),
        )
        .await
        .unwrap();
    client
}

async fn tree(run: &Run) -> Vec<Value> {
    run.user
        .request("rail.tree", ())
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

async fn scene() -> (Run, Client) {
    let run = Run::start().await;
    run.user
        .request("pad.create", json!({"name":"plan","text":"the detail"}))
        .await
        .unwrap();
    let caller = identified(&run, &run.child).await;
    (run, caller)
}

async fn prompt(run: &Run, builder: &Value) -> String {
    run.user
        .request("agent.spawnPrompt", json!({"id":builder["id"]}))
        .await
        .unwrap()["prompt"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn ask(caller: &Client, body: &str) -> u64 {
    caller
        .request(
            "message.send",
            json!({"to":"you","kind":"question","body":body}),
        )
        .await
        .unwrap()["id"]
        .as_u64()
        .unwrap()
}

async fn answer(run: &Run, to: u64, body: &str) {
    run.user
        .request(
            "message.send",
            json!({"to":run.child,"kind":"note","body":body,"replyTo":to}),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn h11153a_an_oversize_order_is_refused_and_the_caller_keeps_running() {
    let (run, caller) = scene().await;
    let before = tree(&run).await.len();
    let err = caller
        .request(
            "agent.handoff",
            json!({"order":order(&"a".repeat(9_000)),"pad":"plan"}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::INVALID_PARAMS);
    assert!(err.message.contains("8192"), "{}", err.message);
    assert!(
        err.message
            .contains("put the detail in the Pad `plan`, keep the order short"),
        "{}",
        err.message
    );
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let nodes = tree(&run).await;
    assert_eq!(nodes.len(), before);
    let node = nodes
        .iter()
        .find(|n| n["id"] == run.child.as_str())
        .unwrap();
    assert!(node["terminal_id"].is_string(), "{node}");
    let sent = run
        .user
        .request("message.list", json!({}))
        .await
        .map(|v| v.as_array().map_or(0, Vec::len))
        .unwrap_or(0);
    assert_eq!(sent, 0);
}

#[tokio::test]
async fn h11153a_an_order_that_fits_after_wrapping_is_handed_off() {
    let (run, caller) = scene().await;
    let builder = caller
        .request(
            "agent.handoff",
            json!({"order":order(&"a".repeat(7_800)),"pad":"plan"}),
        )
        .await
        .unwrap();
    assert_eq!(prompt(&run, &builder).await, BASE);
}

#[tokio::test]
async fn h11191a_an_order_that_fits_only_without_the_pin_line_is_refused_with_pad_advice() {
    let mut run = Run::start().await;
    run.user
        .request("pad.create", json!({"name":"plan","text":"the detail"}))
        .await
        .unwrap();
    let pin = json!({"facts":["one","two"],"draft":"d"});
    let node = run
        .user
        .request(
            "agent.spawn",
            json!({"name":"pinned","cwd":run.dir.path(),"parent":null,"pin":pin,
                "order":{"kind":"work","title":"Pinned","ask":"hold","done":"d","limits":[]}}),
        )
        .await
        .unwrap();
    run.child = node["id"].as_str().unwrap().to_owned();
    let caller = identified(&run, &run.child).await;
    let before = tree(&run).await.len();
    let err = caller
        .request(
            "agent.handoff",
            json!({"order":order(&"a".repeat(8_000)),"pad":"plan"}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::INVALID_PARAMS);
    assert!(
        err.message
            .contains("put the detail in the Pad `plan`, keep the order short"),
        "{}",
        err.message
    );
    assert!(!err.message.contains("body must be"), "{}", err.message);
    let nodes = tree(&run).await;
    assert_eq!(nodes.len(), before);
    assert!(nodes.iter().any(|n| n["id"] == run.child.as_str()));
}

#[tokio::test]
async fn h11153b_the_builder_prompt_lists_the_doors_answers_as_settled() {
    let (run, caller) = scene().await;
    let first = ask(&caller, "which database?").await;
    let second = ask(&caller, "which port?").await;
    answer(&run, second, "8443").await;
    answer(&run, first, "Postgres").await;
    let builder = caller
        .request(
            "agent.handoff",
            json!({"order":order("CI is green"),"pad":"plan"}),
        )
        .await
        .unwrap();
    let text = prompt(&run, &builder).await;
    assert!(text.starts_with(BASE), "{text}");
    let at = |needle: &str| {
        text.find(needle)
            .unwrap_or_else(|| panic!("{needle}: {text}"))
    };
    assert!(at("settled answers") > BASE.len());
    assert!(text.contains("do not ask them again"), "{text}");
    assert!(at("which database?") < at("which port?"));
    assert!(at("Postgres") < at("which port?"));
    assert!(at("8443") > at("which port?"));
}

#[tokio::test]
async fn h11153b_an_unanswered_question_is_listed_as_open() {
    let (run, caller) = scene().await;
    ask(&caller, "which database?").await;
    let builder = caller
        .request(
            "agent.handoff",
            json!({"order":order("CI is green"),"pad":"plan"}),
        )
        .await
        .unwrap();
    let text = prompt(&run, &builder).await;
    assert!(text.contains("which database?\n  - still open"), "{text}");
}

#[tokio::test]
async fn h11153b_no_questions_leaves_the_prompt_unchanged() {
    let (run, caller) = scene().await;
    let builder = caller
        .request(
            "agent.handoff",
            json!({"order":order("CI is green"),"pad":"plan"}),
        )
        .await
        .unwrap();
    assert_eq!(prompt(&run, &builder).await, BASE);
}

#[tokio::test]
async fn h11153b_the_section_stays_within_the_message_limit() {
    let (run, caller) = scene().await;
    let mut ids = Vec::new();
    for n in 0..6 {
        ids.push(ask(&caller, &format!("question {n} {}", "q".repeat(1_500))).await);
    }
    for id in &ids {
        answer(&run, *id, "yes").await;
    }
    let builder = caller
        .request(
            "agent.handoff",
            json!({"order":order("CI is green"),"pad":"plan"}),
        )
        .await
        .unwrap();
    let text = prompt(&run, &builder).await;
    let steer = format!(
        "build\n\nDone when: CI is green\n\nLimits:\n- touch nothing else\n\nDetails:\n{text}"
    );
    assert!(steer.len() <= 8192, "{}", steer.len());
    assert!(
        text.contains("older answers are left out; Pad `plan`"),
        "{text}"
    );
    assert!(text.contains("question 5"), "{text}");
    assert!(!text.contains("question 0"), "{text}");
}

async fn rename(run: &Run, id: &str, name: &str) {
    run.user
        .request("rail.rename", json!({"id":id,"name":name}))
        .await
        .unwrap();
}

async fn name_of(run: &Run, id: &str) -> String {
    tree(run).await.iter().find(|n| n["id"] == id).unwrap()["name"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn note(to: &str) -> Value {
    json!({"to":to,"kind":"note","body":"hello"})
}

#[tokio::test]
async fn h11153c_a_renamed_agents_old_name_names_its_new_one() {
    let (run, _) = scene().await;
    let old = name_of(&run, &run.child).await;
    rename(&run, &run.child, "renamed-away").await;
    let err = run
        .user
        .request("message.send", note(&old))
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::NOT_FOUND);
    assert!(
        err.message.contains(&format!(
            "the Agent formerly named {old} is now renamed-away ({})",
            run.child
        )),
        "{}",
        err.message
    );
}

#[tokio::test]
async fn h11153c_a_name_taken_again_goes_to_its_new_holder() {
    let (mut run, _) = scene().await;
    let old = name_of(&run, &run.child).await;
    let first = run.child.clone();
    rename(&run, &first, "renamed-away").await;
    run.spawn().await;
    let second = run.child.clone();
    rename(&run, &second, &old).await;
    let sent = tokio::time::timeout(BOUND, run.user.request("message.send", note(&old)))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sent["to"], second.as_str());
}

#[tokio::test]
async fn h11153c_an_unknown_name_is_plain_not_found() {
    let (run, _) = scene().await;
    rename(&run, &run.child, "renamed-away").await;
    let err = run
        .user
        .request("message.send", note("never-held"))
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::NOT_FOUND);
    assert!(!err.message.contains("formerly"), "{}", err.message);
}
