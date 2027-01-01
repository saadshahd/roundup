use crate::{child_run, idle, rupd_harness};
use idle::idle;
use serde_json::{Value, json};

fn written(screen: &str, text: &str) -> usize {
    let bytes: Vec<u8> = screen
        .split("BYTE:")
        .skip(1)
        .filter_map(|chunk| u8::from_str_radix(chunk.get(..2)?, 16).ok())
        .collect();
    String::from_utf8_lossy(&bytes).matches(text).count()
}

async fn signal(run: &child_run::Run, event: &str) {
    run.user
        .request(
            "agent.signal",
            json!({"id":run.child,"attempt":run.attempt,"payload":{"hook_event_name":event,"prompt":"busy"}}),
        )
        .await
        .unwrap();
}

async fn reported_job() -> child_run::Run {
    let mut run = child_run::Run::start().await;
    let door = run
        .user
        .request("rail.createWorkstream", json!({"name":"Ship"}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let spawner = rpc::Client::connect(&run.daemon.socket).await.unwrap();
    spawner
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door,"parent":null}}),
        )
        .await
        .unwrap();
    let node = spawner
        .request(
            "agent.spawn",
            json!({"name":"job","parent":door,"cwd":run.dir.path(),"role":"job","prompt":"Do it.","model":"opus",
                "order":{"kind":"work","ask":"Do it.","limits":[]}}),
        )
        .await
        .unwrap();
    run.child = node["id"].as_str().unwrap().to_owned();
    run.terminal = node["terminal_id"].clone();
    run.attempt = node["attempt"].clone();
    run
}

async fn report(run: &child_run::Run) {
    let delivery = tokio::time::timeout(child_run::BOUND, async {
        loop {
            let seen = run
                .user
                .request("agent.instructions", json!({"id":run.child}))
                .await
                .unwrap();
            if let Some(d) = seen["deliveries"]
                .as_array()
                .unwrap()
                .iter()
                .find(|d| d["state"] == "submitted")
            {
                return d["id"].clone();
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let frames = json!([
        {"jsonrpc":"2.0","id":1,"method":"daemon.identify","params":{"actor":{"kind":"agent","id":run.child,"parent":null}}},
        {"jsonrpc":"2.0","id":2,"method":"message.report","params":{"id":run.child,"key":"report-1","delivery":delivery,"result":"done","next":"",
            "state":"reported","target":{"id":"t","revision":"1"},"check":{"kind":"unsupported","source":"none"}}}
    ]);
    std::fs::write(run.dir.path().join("peer-request"), frames.to_string()).unwrap();
    run.write(Value::Null, b"\x02").await.unwrap();
    let result = tokio::time::timeout(child_run::BOUND, async {
        loop {
            if let Ok(text) = std::fs::read_to_string(run.dir.path().join("peer-result")) {
                if let Ok(replies) = serde_json::from_str::<Value>(&text) {
                    return replies;
                }
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(result[1].get("error").is_none(), "{result}");
}

#[tokio::test]
async fn ts24_a_prompt_to_a_reported_idle_agent_is_written_at_once() {
    let run = reported_job().await;
    signal(&run, "UserPromptSubmit").await;
    signal(&run, "Stop").await;
    idle(&run).await;
    report(&run).await;
    idle(&run).await;
    let prompt = run
        .user
        .request("agent.prompt", json!({"id":run.child,"text":"one more"}));
    let accept = async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        signal(&run, "UserPromptSubmit").await;
    };
    let (reply, ()) = tokio::join!(prompt, accept);
    let reply = reply.unwrap();
    assert!(reply["waiting"].is_null(), "{reply}");
    assert_eq!(written(&run.recorded_input().await, "one more"), 1);
    run.finish().await;
}

#[tokio::test]
async fn ts24_a_queued_prompt_names_the_status_that_holds_it() {
    let run = child_run::Run::start().await;
    idle(&run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    signal(&run, "UserPromptSubmit").await;
    let working = run
        .user
        .request("agent.prompt", json!({"id":run.child,"text":"later"}))
        .await
        .unwrap();
    assert_eq!(working["waiting"], true, "{working}");
    assert!(
        working["text"]
            .as_str()
            .unwrap()
            .contains("Agent is working"),
        "{working}"
    );
    run.user
        .request(
            "agent.signal",
            json!({"id":run.child,"attempt":run.attempt,"payload":{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"ls"}}}),
        )
        .await
        .unwrap();
    let asking = run
        .user
        .request("agent.prompt", json!({"id":run.child,"text":"and later"}))
        .await
        .unwrap();
    assert_eq!(asking["waiting"], true, "{asking}");
    assert!(
        asking["text"]
            .as_str()
            .unwrap()
            .contains("Agent is needs-you"),
        "{asking}"
    );
    run.finish().await;
}
